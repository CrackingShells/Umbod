//! Integration tests for `cycles` Step 1 — cycle directory lifecycle.
//!
//! Covers `next_cycle_number`, `latest_cycle`, `last_cycle_mtime`,
//! `create_cycle_dir`, `detect_orphan_cycle`. Each test plants a
//! synthetic project root under `tempdir()` so the host repo is never
//! touched.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use git2::Repository;
use tempfile::tempdir;
use umbod::cycles::{
    create_cycle_dir, cycle_dir_name, detect_orphan_cycle, last_cycle_mtime, latest_cycle,
    next_cycle_number, CyclesError,
};
use umbod::git_ops::tag_cycle;
use umbod::state::TopicState;
use umbod::topics::{enumerate_topics, Topic};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str, state: TopicState) {
    let raw = format!(
        "---\ntopic: {slug}\nstate: {state}\n---\nshort body\n",
        slug = slug,
        state = match state {
            TopicState::Active => "active",
            TopicState::NeedsPiReview => "needs-pi-review",
            TopicState::PiReviewed => "pi-reviewed",
            TopicState::Blocked => "blocked",
            TopicState::Paused => "paused",
            TopicState::Stalled => "stalled",
            TopicState::Closed => "closed",
        }
    );
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: unlike `validate_aggregator.rs`'s /
/// `validate_checks.rs`'s / `validate_fix.rs`'s byte-identical trio,
/// this copy delegates to a local `write_status_md(&topic_dir, slug,
/// TopicState::Active)` helper and uses a different `.expect(...)`
/// message — a real divergence, not a cosmetic one, so it stays put.
fn scaffold_topic(project_root: &Path, slug: &str) -> Topic {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug, TopicState::Active);
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .expect("topic enumerable after scaffolding")
}

fn init_repo_with_commit(dir: &Path) -> (Repository, git2::Oid) {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    let oid = {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap()
    };
    (repo, oid)
}

// --- cycle_dir_name ---------------------------------------------------------

#[test]
fn cycle_lifecycle_dir_name_zero_pads_to_three_digits() {
    assert_eq!(cycle_dir_name(0), "cycle-000");
    assert_eq!(cycle_dir_name(1), "cycle-001");
    assert_eq!(cycle_dir_name(42), "cycle-042");
    assert_eq!(cycle_dir_name(999), "cycle-999");
    assert_eq!(cycle_dir_name(1000), "cycle-1000");
}

// --- next_cycle_number ------------------------------------------------------

#[test]
fn cycle_lifecycle_next_cycle_number_zero_when_no_cycles() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert_eq!(next_cycle_number(&topic).unwrap(), 0);
}

#[test]
fn cycle_lifecycle_next_cycle_number_returns_max_plus_one() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::create_dir_all(topic.cycles_dir.join("cycle-000")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("cycle-001")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("cycle-005")).unwrap();
    assert_eq!(next_cycle_number(&topic).unwrap(), 6);
}

#[test]
fn cycle_lifecycle_next_cycle_number_skips_non_cycle_dirs() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::create_dir_all(topic.cycles_dir.join("cycle-002")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("notes")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("cycle-bogus")).unwrap();
    fs::write(topic.cycles_dir.join("README.md"), "not a cycle").unwrap();
    assert_eq!(next_cycle_number(&topic).unwrap(), 3);
}

// --- latest_cycle -----------------------------------------------------------

#[test]
fn cycle_lifecycle_latest_cycle_none_when_no_cycles() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert_eq!(latest_cycle(&topic).unwrap(), None);
}

#[test]
fn cycle_lifecycle_latest_cycle_returns_max() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::create_dir_all(topic.cycles_dir.join("cycle-001")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("cycle-007")).unwrap();
    fs::create_dir_all(topic.cycles_dir.join("cycle-003")).unwrap();
    assert_eq!(latest_cycle(&topic).unwrap(), Some(7));
}

// --- last_cycle_mtime -------------------------------------------------------

#[test]
fn cycle_lifecycle_last_cycle_mtime_none_when_no_cycles() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert_eq!(last_cycle_mtime(&topic).unwrap(), None);
}

#[test]
fn cycle_lifecycle_last_cycle_mtime_none_when_handoff_missing() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::create_dir_all(topic.cycles_dir.join("cycle-000")).unwrap();
    // Cycle dir exists but no HANDOFF.md inside (orphan).
    assert_eq!(last_cycle_mtime(&topic).unwrap(), None);
}

#[test]
fn cycle_lifecycle_last_cycle_mtime_returns_handoff_mtime() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    fs::create_dir_all(&cycle_dir).unwrap();
    fs::write(cycle_dir.join("HANDOFF.md"), "hello\n").unwrap();
    let earlier = last_cycle_mtime(&topic).unwrap().unwrap();

    // Sleep briefly, then bump mtime by writing a fresher cycle.
    thread::sleep(Duration::from_millis(20));
    let cycle_dir2 = topic.cycles_dir.join("cycle-001");
    fs::create_dir_all(&cycle_dir2).unwrap();
    fs::write(cycle_dir2.join("HANDOFF.md"), "second\n").unwrap();
    let later = last_cycle_mtime(&topic).unwrap().unwrap();
    assert!(later >= earlier, "later cycle's mtime must be >= earlier");
}

// --- create_cycle_dir -------------------------------------------------------

#[test]
fn cycle_lifecycle_create_cycle_dir_creates_zero_padded_dir() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let path = create_cycle_dir(&topic, 7).unwrap();
    assert!(path.is_dir());
    assert!(path.ends_with("cycle-007"));
}

#[test]
fn cycle_lifecycle_create_cycle_dir_creates_parent_cycles_dir() {
    // First-cycle topic: `cycles/` itself does not yet exist on disk.
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert!(!topic.cycles_dir.exists());
    let path = create_cycle_dir(&topic, 0).unwrap();
    assert!(topic.cycles_dir.is_dir());
    assert!(path.is_dir());
}

#[test]
fn cycle_lifecycle_create_cycle_dir_refuses_if_present() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    let err = create_cycle_dir(&topic, 0).unwrap_err();
    assert!(matches!(err, CyclesError::CycleDirExists { .. }), "got: {err:?}");
}

// --- detect_orphan_cycle ----------------------------------------------------

#[test]
fn cycle_lifecycle_detect_orphan_none_when_no_cycles() {
    let dir = tempdir().unwrap();
    let (repo, _head) = init_repo_with_commit(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), None);
}

#[test]
fn cycle_lifecycle_detect_orphan_some_when_latest_lacks_tag() {
    let dir = tempdir().unwrap();
    let (repo, _head) = init_repo_with_commit(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    // Plant cycles 0 and 1 on disk; never tag them.
    create_cycle_dir(&topic, 0).unwrap();
    create_cycle_dir(&topic, 1).unwrap();
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), Some(1));
}

#[test]
fn cycle_lifecycle_detect_orphan_none_when_latest_is_tagged() {
    let dir = tempdir().unwrap();
    let (repo, head) = init_repo_with_commit(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    create_cycle_dir(&topic, 1).unwrap();
    // Tag cycle 1 (= the latest on disk) at HEAD.
    tag_cycle(&repo, "alpha", 1, head).unwrap();
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), None);
}

#[test]
fn cycle_lifecycle_detect_orphan_only_considers_latest() {
    // If cycle 0 is untagged but cycle 1 is tagged, the latest (1) is
    // not orphan — earlier untagged cycles are not flagged here.
    let dir = tempdir().unwrap();
    let (repo, head) = init_repo_with_commit(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    create_cycle_dir(&topic, 1).unwrap();
    tag_cycle(&repo, "alpha", 1, head).unwrap();
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), None);
}
