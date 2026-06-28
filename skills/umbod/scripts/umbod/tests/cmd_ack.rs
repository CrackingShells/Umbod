//! Integration tests for `umbod ack <topic>`.
//!
//! Two test groups:
//!
//! 1. **State path.** Tests that arrange a synthetic topic root under a
//!    bare `tempfile::tempdir()` (no `git init`) — the commit step in
//!    `run_ack` is opportunistic and skips cleanly when the project root
//!    is not a repository. These tests cover the synchronous
//!    `needs-pi-review → pi-reviewed` transition, the stall-counter reset,
//!    idempotency on an already-`pi-reviewed` topic, and refusal on
//!    `paused` / `closed`.
//!
//! 2. **Commit path.** Tests that bootstrap a real git repository
//!    via libgit2, scaffold the four PI files at
//!    `<project_root>/__threads__/<topic>/`, and exercise the
//!    post-amendment-A1 commit step. Assertions cover:
//!    commit-when-changed, no-commit-when-no-changes, that
//!    unrelated staged changes are not swept into the ack commit,
//!    and idempotency across multiple back-to-back runs.

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::ack::run_ack;
use umbod::state::{
    parse_status, read_stall_counter, write_stall_counter, Priority, ReviewCadence,
    StatusFrontmatter, TopicState,
};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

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
fn cmd_ack_sets_state_pi_reviewed_from_needs_pi_review() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));
    let topic_root = dir.path().join("__threads__").join(TOPIC);
    // Seed a non-zero stall counter so we can prove ack resets it.
    write_stall_counter(&topic_root, 2).unwrap();

    run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ack must succeed from needs-pi-review");

    let (status, _body) = parse_status(&topic_root.join("STATUS.md")).expect("parse STATUS");
    assert_eq!(
        status.state,
        TopicState::PiReviewed,
        "ack must persist the pi-reviewed state"
    );
    assert_eq!(
        read_stall_counter(&topic_root).unwrap(),
        0,
        "ack is a resolution signal — the stall counter must reset"
    );
    // The marker path is fully retired: no `.umbod/ack` file is written.
    assert!(
        !topic_root.join(".umbod").join("ack").exists(),
        "ack must not write a marker file anymore"
    );
}

#[test]
fn cmd_ack_on_pi_reviewed_is_idempotent() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::PiReviewed));
    let topic_root = dir.path().join("__threads__").join(TOPIC);

    // A second ack on an already-pi-reviewed topic is a no-op on state and
    // must not error.
    run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ack on pi-reviewed must succeed");

    let (status, _body) = parse_status(&topic_root.join("STATUS.md")).expect("parse STATUS");
    assert_eq!(status.state, TopicState::PiReviewed);
}

#[test]
fn cmd_ack_refuses_when_paused() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Paused));

    let err = run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect_err("ack must refuse paused");
    let msg = err.to_string();
    assert!(msg.contains("paused"), "expected paused-refusal, got: {msg}");
    assert!(
        msg.contains("umbod resume"),
        "expected resume hint, got: {msg}"
    );

    // State must be untouched by the refusal.
    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let (status, _body) = parse_status(&topic_root.join("STATUS.md")).expect("parse STATUS");
    assert_eq!(status.state, TopicState::Paused, "refusal must not mutate state");
}

#[test]
fn cmd_ack_refuses_when_closed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Closed));

    let err = run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect_err("ack must refuse closed");
    let msg = err.to_string();
    assert!(msg.contains("closed"), "expected closed-refusal, got: {msg}");
    assert!(
        msg.contains("umbod reopen"),
        "expected reopen hint, got: {msg}"
    );
}

#[test]
fn cmd_ack_errors_when_status_missing() {
    let dir = tempdir().unwrap();
    let topic_dir = dir.path().join("__threads__").join(TOPIC);
    fs::create_dir_all(&topic_dir).unwrap();
    // STATUS.md intentionally absent.

    let err = run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect_err("must surface missing STATUS");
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
/// `umbod ack` has a `HEAD` to commit against. Configures user.name /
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
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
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
/// commit them on the current branch via libgit2 so `umbod ack` sees a
/// clean baseline (no pending changes) until a test edits one of the
/// PI files.
///
/// Returns the absolute path to the topic directory.
fn scaffold_topic_on_main(
    repo: &Repository,
    project_root: &Path,
    slug: &str,
    state: TopicState,
) -> PathBuf {
    let fm = StatusFrontmatter {
        topic: slug.to_owned(),
        state,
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
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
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
    let topic_dir =
        scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::NeedsPiReview);

    // Edit INTENT.md so there is a pending change to commit.
    fs::write(
        topic_dir.join("INTENT.md"),
        "# Brief\n\nupdated content\n",
    )
    .unwrap();

    let baseline = head_oid_hex(&repo);
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack must succeed");

    let new_head = head_oid_hex(&repo);
    assert_ne!(
        baseline, new_head,
        "umbod ack must create a new commit when INTENT.md differs"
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
    // Start from `active` so ack makes no state change — a `needs-pi-review`
    // start would (correctly) commit the `→ pi-reviewed` STATUS edit.
    scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::Active);

    let baseline = head_oid_hex(&repo);

    // Two acks back-to-back without any PI-file edits between.
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("first ack");
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("second ack");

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
    let topic_dir =
        scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::NeedsPiReview);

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

    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack must succeed");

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
    // `active` start → every ack is a pure no-op on state, so no commits.
    scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::Active);

    let baseline = head_oid_hex(&repo);

    // Three runs back-to-back with no edits between.
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #1");
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #2");
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #3");

    let after = head_oid_hex(&repo);
    assert_eq!(
        baseline, after,
        "three idempotent acks with no edits → zero new commits"
    );
}
