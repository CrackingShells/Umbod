//! Integration tests for `cycles` Step 3 — cycle-dir immutability hash.
//!
//! Each test plants a tempdir-rooted topic, finalises a cycle, stores
//! its hash via `store_cycle_hash`, then verifies that a hand-edit to
//! any of the three cycle files surfaces as
//! `CyclesError::ImmutabilityDrift`.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cycles::{
    check_cycle_immutability, compute_cycle_dir_hash, create_cycle_dir, cycle_dir_path,
    cycle_hash_ref_name, load_cycle_hash, store_cycle_hash_compat as store_cycle_hash,
    write_cycle_files, CyclesError, FinishCycleArgs, Outcome,
};
use umbod::topics::{enumerate_topics, Topic};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: differs from
/// `validate_aggregator.rs`/`validate_checks.rs`/`validate_fix.rs`'s
/// byte-identical trio only in the `INTENT.md` seed text ("intent\n" vs
/// "intent body\n") — a real, if small, divergence, so this copy is
/// left in place rather than assumed identical.
fn scaffold_topic(project_root: &Path, slug: &str) -> Topic {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug);
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .expect("topic enumerable")
}

fn init_repo(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    repo
}

fn finalize_cycle(topic: &Topic, n: u32) {
    create_cycle_dir(topic, n).unwrap();
    // `write_cycle_files` seals whatever is already at
    // `<cycle_dir>/WORKLOG.md` in place; it no longer copies bytes in
    // from an external source path, so this fixture must seed the file
    // itself before finalizing.
    fs::write(cycle_dir_path(topic, n).join("WORKLOG.md"), "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    let args = FinishCycleArgs {
        next_decision: "decide",
        artifacts: &empty,
        roadmap_refs: &empty,
        outcome: Outcome::Open,
    };
    write_cycle_files(topic, n, args).unwrap();
}

/// Make a read-only file writable so the test can simulate a hand edit.
fn make_writable(path: &Path) {
    let mut perms = fs::metadata(path).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        perms.set_mode(0o644);
    }
    #[cfg(not(unix))]
    {
        perms.set_readonly(false);
    }
    fs::set_permissions(path, perms).unwrap();
}

// --- happy path -------------------------------------------------------------

#[test]
fn cycle_immutability_compute_hash_is_deterministic() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h1 = compute_cycle_dir_hash(&cycle_dir).unwrap();
    let h2 = compute_cycle_dir_hash(&cycle_dir).unwrap();
    assert_eq!(h1, h2);
}

#[test]
fn cycle_immutability_hash_ref_name_format() {
    assert_eq!(
        cycle_hash_ref_name("alpha", 0),
        "refs/umbod/cycle-hashes/alpha/000"
    );
    assert_eq!(
        cycle_hash_ref_name("multi-word", 12),
        "refs/umbod/cycle-hashes/multi-word/012"
    );
}

#[test]
fn cycle_immutability_store_then_load_roundtrip() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h = compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h).unwrap();
    let loaded = load_cycle_hash(&repo, "alpha", 0).unwrap();
    assert_eq!(loaded, Some(h));
}

#[test]
fn cycle_immutability_load_returns_none_when_ref_missing() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let loaded = load_cycle_hash(&repo, "alpha", 0).unwrap();
    assert!(loaded.is_none());
}

#[test]
fn cycle_immutability_check_passes_after_store() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h = compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h).unwrap();
    check_cycle_immutability(&topic, &repo, 0).unwrap();
}

// --- drift detection --------------------------------------------------------

#[test]
fn cycle_immutability_check_detects_handoff_edit() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h = compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h).unwrap();

    // Simulate a hand-edit to HANDOFF.md: chmod writable, append a byte.
    let handoff = cycle_dir.join("HANDOFF.md");
    make_writable(&handoff);
    let mut content = fs::read_to_string(&handoff).unwrap();
    content.push_str("# tampering\n");
    fs::write(&handoff, content).unwrap();

    let err = check_cycle_immutability(&topic, &repo, 0).unwrap_err();
    assert!(
        matches!(err, CyclesError::ImmutabilityDrift { .. }),
        "got: {err:?}"
    );
}

#[test]
fn cycle_immutability_check_detects_artifacts_edit() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h = compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h).unwrap();

    let artifacts = cycle_dir.join("ARTIFACTS.md");
    make_writable(&artifacts);
    fs::write(&artifacts, "tampered\n").unwrap();

    let err = check_cycle_immutability(&topic, &repo, 0).unwrap_err();
    assert!(
        matches!(err, CyclesError::ImmutabilityDrift { .. }),
        "got: {err:?}"
    );
}

#[test]
fn cycle_immutability_check_detects_worklog_edit() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let h = compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h).unwrap();

    let worklog = cycle_dir.join("WORKLOG.md");
    make_writable(&worklog);
    fs::write(&worklog, "tampered\n").unwrap();

    let err = check_cycle_immutability(&topic, &repo, 0).unwrap_err();
    assert!(
        matches!(err, CyclesError::ImmutabilityDrift { .. }),
        "got: {err:?}"
    );
}

#[test]
fn cycle_immutability_check_drifts_when_ref_missing() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    // Note: never stored the hash.
    let err = check_cycle_immutability(&topic, &repo, 0).unwrap_err();
    assert!(
        matches!(err, CyclesError::ImmutabilityDrift { .. }),
        "got: {err:?}"
    );
}

#[test]
fn cycle_immutability_distinct_cycles_have_distinct_refs() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    finalize_cycle(&topic, 0);
    finalize_cycle(&topic, 1);
    let h0 = compute_cycle_dir_hash(&topic.cycles_dir.join("cycle-000")).unwrap();
    let h1 = compute_cycle_dir_hash(&topic.cycles_dir.join("cycle-001")).unwrap();
    store_cycle_hash(&repo, "alpha", 0, &h0).unwrap();
    store_cycle_hash(&repo, "alpha", 1, &h1).unwrap();
    assert_eq!(load_cycle_hash(&repo, "alpha", 0).unwrap(), Some(h0));
    assert_eq!(load_cycle_hash(&repo, "alpha", 1).unwrap(), Some(h1));
}
