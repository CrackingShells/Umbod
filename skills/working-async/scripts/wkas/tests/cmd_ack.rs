//! Integration tests for `wkas ack <topic>`.
//!
//! Two test groups:
//!
//! 1. **Marker-only path.** Tests that arrange a synthetic topic root
//!    under a bare `tempfile::tempdir()` (no `git init`) — the commit
//!    step in `run_ack` is opportunistic and skips cleanly when the
//!    project root is not a repository. These tests cover marker
//!    creation, refusal on `paused` / `closed`, and the auto-flip
//!    path picking the marker up as a [`SignalClass::WkasAck`].
//!
//! 2. **Commit path.** Tests that bootstrap a real git repository
//!    via libgit2, scaffold the four PI files at
//!    `<project_root>/__threads__/<topic>/`, and exercise the
//!    post-amendment-A1 commit step. Assertions cover:
//!    commit-when-changed, no-commit-when-no-changes, that
//!    unrelated staged changes are not swept into the ack commit,
//!    and idempotency across multiple back-to-back runs.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use wkas::commands::pi::ack::run_ack;
use wkas::state::{
    auto_flip, classify_signal, AutoFlipEvent, Priority, ReviewCadence, SignalClass,
    SnapshotLoader, StatusFrontmatter, TopicState,
};

const TOPIC: &str = "alpha";

/// In-memory snapshot loader — `auto_flip` requires *some* loader, but
/// for the ack-marker path it never has to consult one.
#[derive(Default)]
struct EmptySnapshots;

impl SnapshotLoader for EmptySnapshots {
    fn load_snapshot(&self, _topic: &str, _cycle: u32) -> anyhow::Result<HashMap<String, Vec<u8>>> {
        Ok(HashMap::new())
    }
}

fn default_status(slug: &str, state: TopicState) -> StatusFrontmatter {
    StatusFrontmatter {
        topic: slug.to_owned(),
        state,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    }
}

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` directory so `classify_signal`'s
/// `last_cycle_number` lookup resolves.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(topic_dir.join("cycles").join("cycle-001")).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

#[test]
fn cmd_ack_writes_marker_file_under_topic_dot_wkas_dir() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed from needs-pi-review");

    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    assert!(marker.is_file(), "ack marker must exist at {}", marker.display());
    let body = fs::read_to_string(&marker).unwrap();
    assert!(
        body.trim().len() >= 10,
        "marker body should contain a timestamp line, got: {body:?}"
    );
}

#[test]
fn cmd_ack_marker_classifies_as_wkas_ack_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed");

    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let snaps = EmptySnapshots;
    let signal = classify_signal(&topic_root, TOPIC, &snaps).expect("classify");
    assert_eq!(signal, SignalClass::WkasAck);
}

#[test]
fn cmd_ack_drives_auto_flip_needs_pi_review_to_active() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed");

    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let snaps = EmptySnapshots;
    let mut status = default_status(TOPIC, TopicState::NeedsPiReview);
    let events = auto_flip(&topic_root, &mut status, &snaps).expect("auto_flip");

    assert_eq!(status.state, TopicState::Active);
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        AutoFlipEvent::NeedsPiReviewToActive { signal: SignalClass::WkasAck }
    ));
}

#[test]
fn cmd_ack_refuses_when_paused() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Paused));

    let err = run_ack(TOPIC, dir.path(), false).expect_err("ack must refuse paused");
    let msg = err.to_string();
    assert!(msg.contains("paused"), "expected paused-refusal, got: {msg}");
    assert!(
        msg.contains("wkas resume"),
        "expected resume hint, got: {msg}"
    );

    // Marker must NOT have been written.
    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    assert!(!marker.exists(), "no marker should be written on refusal");
}

#[test]
fn cmd_ack_refuses_when_closed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Closed));

    let err = run_ack(TOPIC, dir.path(), false).expect_err("ack must refuse closed");
    let msg = err.to_string();
    assert!(msg.contains("closed"), "expected closed-refusal, got: {msg}");
    assert!(
        msg.contains("wkas reopen"),
        "expected reopen hint, got: {msg}"
    );
}

#[test]
fn cmd_ack_is_idempotent_overwrites_existing_marker() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("first ack");
    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    let first = fs::read_to_string(&marker).unwrap();

    // A second ack should overwrite (truncate) without erroring.
    run_ack(TOPIC, dir.path(), false).expect("second ack");
    let second = fs::read_to_string(&marker).unwrap();
    // Both bodies are timestamps; either is acceptable so long as the
    // file is well-formed and non-empty.
    assert!(!first.trim().is_empty());
    assert!(!second.trim().is_empty());
}

#[test]
fn cmd_ack_errors_when_status_missing() {
    let dir = tempdir().unwrap();
    let topic_dir = dir.path().join("__threads__").join(TOPIC);
    fs::create_dir_all(&topic_dir).unwrap();
    // STATUS.md intentionally absent.

    let err = run_ack(TOPIC, dir.path(), false).expect_err("must surface missing STATUS");
    let msg = err.to_string();
    assert!(msg.contains("STATUS"), "expected STATUS in error, got: {msg}");
}

// ---------------------------------------------------------------------------
// Commit-path tests (post-amendment-A1)
//
// These bootstrap a real git repository so `run_ack`'s commit step has
// somewhere to land its `pi-ack(<topic>): ...` commit.
// ---------------------------------------------------------------------------

/// Initialise a fresh repo with a `main` branch and one seed commit so
/// `wkas ack` has a `HEAD` to commit against. Configures user.name /
/// user.email so libgit2 signature lookup never falls back to the
/// global config (which may be unset in CI sandboxes).
///
/// Pattern mirrored from `tests/commit_format.rs::init_repo_with_main_commit`,
/// kept inline rather than shared via `#[path]` so the cmd_ack suite
/// stays self-contained.
fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("git init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "wkas-test").unwrap();
        cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    let current_name: Option<String> = {
        let head = repo.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let mut branch = repo.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
    repo
}

/// Scaffold the four PI files for `slug` at the project-root path and
/// commit them on the current branch via libgit2 so `wkas ack` sees a
/// clean baseline (no pending changes) until a test edits one of the
/// PI files.
///
/// Returns the absolute path to the topic directory.
fn scaffold_topic_on_main(repo: &Repository, project_root: &Path, slug: &str) -> PathBuf {
    let fm = StatusFrontmatter {
        topic: slug.to_owned(),
        state: TopicState::NeedsPiReview,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    };
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(topic_dir.join("cycles").join("cycle-001")).unwrap();
    let yaml = serde_yaml::to_string(&fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: scaffold topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();

    let mut idx = repo.index().unwrap();
    let rel = Path::new("__threads__").join(slug);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        idx.add_path(&rel.join(name)).unwrap();
    }
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let msg = format!("feat({slug}): scaffold topic");
    repo.commit(Some("HEAD"), &sig, &sig, &msg, &tree, &[&parent])
        .unwrap();
    topic_dir
}

/// Read HEAD's commit OID as a hex string.
fn head_oid_hex(repo: &Repository) -> String {
    repo.head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
        .to_string()
}

/// Walk the tree of `commit_oid` and return the set of file paths it
/// contains, sorted lexicographically.
fn tree_paths(repo: &Repository, commit_oid_hex: &str) -> Vec<String> {
    let oid = git2::Oid::from_str(commit_oid_hex).unwrap();
    let commit = repo.find_commit(oid).unwrap();
    let tree = commit.tree().unwrap();
    let mut out: Vec<String> = Vec::new();
    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        if entry.kind() == Some(git2::ObjectType::Blob) {
            // EXPLICIT: `dir` ends with `/` (or is empty for the root)
            // per the libgit2 contract; `entry.name()` is the basename.
            let name = entry.name().unwrap_or("");
            out.push(format!("{dir}{name}"));
        }
        git2::TreeWalkResult::Ok
    })
    .unwrap();
    out.sort();
    out
}

#[test]
fn cmd_ack_commits_pi_edits_when_changed() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = init_repo_with_main_commit(project_root);
    let topic_dir = scaffold_topic_on_main(&repo, project_root, TOPIC);

    // Edit INTENT.md so there is a pending change to commit.
    fs::write(
        topic_dir.join("INTENT.md"),
        "# Brief\n\nupdated content\n",
    )
    .unwrap();

    let baseline = head_oid_hex(&repo);
    run_ack(TOPIC, project_root, false).expect("ack must succeed");

    let new_head = head_oid_hex(&repo);
    assert_ne!(
        baseline, new_head,
        "wkas ack must create a new commit when INTENT.md differs"
    );

    // Verify the new commit's message starts with the pi-ack prefix.
    let oid = git2::Oid::from_str(&new_head).unwrap();
    let commit = repo.find_commit(oid).unwrap();
    let msg = commit.summary().unwrap_or("");
    let expected_prefix = format!("pi-ack({TOPIC}):");
    assert!(
        msg.starts_with(&expected_prefix),
        "commit summary `{msg}` must start with `{expected_prefix}`"
    );

    // The commit's tree must contain the four PI files at the
    // canonical path. (The whole tree is reachable; we just check
    // the four PI paths are present.)
    let paths = tree_paths(&repo, &new_head);
    let topic_rel = format!("__threads__/{TOPIC}");
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        let want = format!("{topic_rel}/{name}");
        assert!(
            paths.contains(&want),
            "commit tree must contain `{want}`; saw {paths:?}"
        );
    }
}

#[test]
fn cmd_ack_no_commit_when_no_changes() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = init_repo_with_main_commit(project_root);
    scaffold_topic_on_main(&repo, project_root, TOPIC);

    let baseline = head_oid_hex(&repo);

    // Two acks back-to-back without any PI-file edits between.
    run_ack(TOPIC, project_root, false).expect("first ack");
    run_ack(TOPIC, project_root, false).expect("second ack");

    let after = head_oid_hex(&repo);
    assert_eq!(
        baseline, after,
        "no PI edits → no new commits; HEAD must be unchanged"
    );
}

#[test]
fn cmd_ack_ignores_unrelated_staged_changes() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = init_repo_with_main_commit(project_root);
    let topic_dir = scaffold_topic_on_main(&repo, project_root, TOPIC);

    // Edit one PI file (legitimate ack-input).
    fs::write(
        topic_dir.join("INTENT.md"),
        "# Brief\n\nfresh\n",
    )
    .unwrap();

    // Create AND stage an unrelated file at the project root, OUTSIDE
    // `__threads__/`. The ack-commit must not pick this up.
    let draft_path = project_root.join("draft.md");
    fs::write(&draft_path, "scratch notes\n").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("draft.md")).unwrap();
        idx.write().unwrap();
    }

    run_ack(TOPIC, project_root, false).expect("ack must succeed");

    let new_head = head_oid_hex(&repo);
    let paths = tree_paths(&repo, &new_head);

    // The new commit's tree contains the four PI files (carried
    // forward from the seed commit) but MUST NOT contain `draft.md`.
    assert!(
        !paths.contains(&"draft.md".to_owned()),
        "ack commit tree must not contain unrelated `draft.md`; saw {paths:?}"
    );

    // The unrelated staged change must remain in the index, untouched
    // — a subsequent `git commit` would pick it up.
    let idx = repo.index().unwrap();
    let entry = idx
        .get_path(Path::new("draft.md"), 0)
        .expect("draft.md must still be staged in the index");
    let blob = repo.find_blob(entry.id).unwrap();
    assert_eq!(
        blob.content(),
        b"scratch notes\n",
        "staged blob for draft.md must be untouched"
    );
}

#[test]
fn cmd_ack_multiple_runs_idempotent() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = init_repo_with_main_commit(project_root);
    scaffold_topic_on_main(&repo, project_root, TOPIC);

    let baseline = head_oid_hex(&repo);

    // Three runs back-to-back with no edits between. Marker file
    // mtime updates each time (fine — we only assert on commit count).
    run_ack(TOPIC, project_root, false).expect("ack #1");
    run_ack(TOPIC, project_root, false).expect("ack #2");
    run_ack(TOPIC, project_root, false).expect("ack #3");

    let after = head_oid_hex(&repo);
    assert_eq!(
        baseline, after,
        "three idempotent acks with no edits → zero new commits"
    );
}
