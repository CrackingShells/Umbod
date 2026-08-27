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

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{OutputMode, PriorityLevel};
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::priority::run_priority;
use umbod::state::{
    parse_status, read_stall_counter, write_stall_counter, Priority, ReviewCadence,
    StatusFrontmatter, TopicState,
};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` directory so `classify_signal`'s
/// `last_cycle_number` lookup resolves.
/// NOT moved to `tests/common`: byte-identical to `selection_semantics.rs`'s
/// copy, but the wider `make_topic` family (8 same-signature copies
/// across the suite) is NOT byte-identical -- seed content (INBOX.md
/// text, cycle-dir presence, INTENT.md body) genuinely diverges at 6
/// of the other 7 sites -- so only this byte-identical pair would be
/// mergeable, and merging just a pair while 6 siblings keep the same
/// name would be more confusing than it is worth. Left in place, per
/// this file's standalone-legibility convention (see
/// `scaffold_topic_on_main`'s doc comment above).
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::NeedsPiReview));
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::PiReviewed));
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Paused));

    let err = run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect_err("ack must refuse paused");
    let msg = err.to_string();
    assert!(msg.contains("paused"), "expected paused-refusal, got: {msg}");
    assert!(
        msg.contains("umbod resume"),
        "expected resume hint, got: {msg}"
    );
    common::expect_refused(&err);

    // State must be untouched by the refusal.
    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let (status, _body) = parse_status(&topic_root.join("STATUS.md")).expect("parse STATUS");
    assert_eq!(status.state, TopicState::Paused, "refusal must not mutate state");
}

#[test]
fn cmd_ack_refuses_when_closed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Closed));

    let err = run_ack(TOPIC, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect_err("ack must refuse closed");
    let msg = err.to_string();
    assert!(msg.contains("closed"), "expected closed-refusal, got: {msg}");
    assert!(
        msg.contains("umbod reopen"),
        "expected reopen hint, got: {msg}"
    );
    common::expect_refused(&err);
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
    common::expect_not_found(&err);
}

// ---------------------------------------------------------------------------
// Commit-path tests (post-amendment-A1)
//
// These bootstrap a real git repository so `run_ack`'s commit step has
// somewhere to land its `pi-ack(<topic>): ...` commit.
// ---------------------------------------------------------------------------

/// Scaffold the four PI files for `slug` at the project-root path and
/// commit them on the current branch via libgit2 so `umbod ack` sees a
/// clean baseline (no pending changes) until a test edits one of the
/// PI files.
///
/// Returns the absolute path to the topic directory.
///
/// Kept inline (as are [`tree_paths`] and [`head_oid_hex`] below)
/// rather than moved to `tests/common`, so this suite stays legible
/// standalone. This is a narrower version of the objection this file
/// used to carry against `init_repo_with_main_commit` — that objection
/// was really about `#[path]`'s footguns, which `tests/common/`
/// (a directory module, not `#[path]`) does not have, so
/// `init_repo_with_main_commit` and `default_status` did move. Only
/// this trio — the fixtures that make the commit-path test group
/// readable without following a jump to `tests/common` — stays put.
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

/// Read the bytes of `rel_path` (POSIX-form, e.g.
/// `__threads__/alpha/QUESTIONS.md`) as it exists in `commit_oid_hex`'s
/// tree.
///
/// Deliberately reads out of the commit object, never the working
/// tree: the content-reversion defect this backs (see
/// `ack_then_priority_preserves_acked_content` below) leaves the
/// working tree holding the correct bytes while the committed
/// history is wrong, so a worktree read would not observe it.
fn read_head_blob(repo: &Repository, commit_oid_hex: &str, rel_path: &str) -> Vec<u8> {
    let oid = git2::Oid::from_str(commit_oid_hex).unwrap();
    let commit = repo.find_commit(oid).unwrap();
    let tree = commit.tree().unwrap();
    let entry = tree.get_path(Path::new(rel_path)).unwrap_or_else(|e| {
        panic!("path `{rel_path}` not found in commit `{commit_oid_hex}`: {e}")
    });
    let object = entry.to_object(repo).unwrap();
    let blob = object
        .as_blob()
        .unwrap_or_else(|| panic!("`{rel_path}` in `{commit_oid_hex}` did not peel to a blob"));
    blob.content().to_vec()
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
    let repo = common::init_repo_with_main_commit(project_root);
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

    // Tracked-only (not `assert_repo_clean_untracked`): this fixture
    // plants no `.gitignore`, and `reset_stall_counter` writes an
    // untracked `.umbod/` that an untracked-inclusive scan would flag
    // for a reason unrelated to the invariant under test. This is the
    // load-bearing assertion for Defect A (the phantom-dirty index):
    // without the fix, `ack` leaves the on-disk index holding each PI
    // file's pre-commit blob, and `git status` reports a phantom `MM`
    // even though the new HEAD is byte-identical to the worktree.
    common::assert_repo_clean_tracked(&repo, "after cmd_ack_commits_pi_edits_when_changed");
}

#[test]
fn cmd_ack_no_commit_when_no_changes() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = common::init_repo_with_main_commit(project_root);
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
    let repo = common::init_repo_with_main_commit(project_root);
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

    // The new commit's tree contains the four PI files (carried forward
    // from the seed commit) but MUST NOT contain `draft.md`; the
    // unrelated staged change must remain in the index, untouched — a
    // subsequent `git commit` would pick it up.
    common::assert_unrelated_staged_file_untouched(
        &repo,
        git2::Oid::from_str(&new_head).unwrap(),
        "draft.md",
        b"scratch notes\n",
    );
}

#[test]
fn cmd_ack_multiple_runs_idempotent() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = common::init_repo_with_main_commit(project_root);
    // `active` start → every ack is a pure no-op on state, so no commits.
    scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::Active);

    let baseline = head_oid_hex(&repo);

    // Three runs back-to-back with no edits between. This test's
    // subject is "no edits ⇒ no commits" (see the HEAD-unchanged
    // assertion below) — with `Active` and nothing touched, every one
    // of the three calls takes the `NoChanges` path and never reaches
    // the commit code at all. The cleanliness assertions after each
    // run are cheap consistency checks on that no-op path; they CANNOT
    // catch a partial index-refresh bug (e.g. a fix that only
    // refreshes on the final commit-producing call), because no commit
    // ever happens here to refresh in the first place. That property
    // is covered separately by
    // `ack_leaves_repo_clean_after_each_of_several_commits`, which
    // forces every one of its three runs down the commit path.
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #1");
    common::assert_repo_clean_tracked(&repo, "after cmd_ack_multiple_runs_idempotent ack #1");
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #2");
    common::assert_repo_clean_tracked(&repo, "after cmd_ack_multiple_runs_idempotent ack #2");
    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack #3");
    common::assert_repo_clean_tracked(&repo, "after cmd_ack_multiple_runs_idempotent ack #3");

    let after = head_oid_hex(&repo);
    assert_eq!(
        baseline, after,
        "three idempotent acks with no edits → zero new commits"
    );
}

/// Content-reversion regression guard (ack_fix.md Step 2).
///
/// A cleanliness assertion after `ack` (the tests above) does not by
/// itself prove this property: the stale on-disk index Defect A
/// leaves behind is silently swept into ANY later command that stages
/// one path into the LIVE on-disk index and calls
/// `index.write_tree()` — `priority` (and the whole `state_change`
/// family) does exactly that for `STATUS.md`. `write_tree()`
/// serialises the WHOLE index, including the stale pre-ack blobs for
/// files `ack` committed but never refreshed, so a commit that
/// touches only `STATUS.md` silently reverts `QUESTIONS.md` in the
/// committed history. This test acks a real question into
/// `QUESTIONS.md`, runs `priority`, and asserts the question is STILL
/// present in the new `HEAD` — read out of the commit tree, never the
/// working tree (see [`read_head_blob`]'s doc comment for why).
///
/// This test is authored to FAIL against pristine (pre-fix) `ack` —
/// see the leaf's falsifiability gate for the observed failure.
#[test]
fn ack_then_priority_preserves_acked_content() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = common::init_repo_with_main_commit(project_root);
    // `Active` start: ack makes no FSM/STATUS write of its own, so the
    // only pending PI file below is QUESTIONS.md — isolating the
    // assertion to a single-file ack commit, the exact shape that
    // trips the mechanism under test.
    let topic_dir = scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::Active);

    let question = "# Questions\n\n- is this cycle blocked on the migration?\n";
    fs::write(topic_dir.join("QUESTIONS.md"), question).unwrap();

    run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("ack must succeed");

    let questions_rel = format!("__threads__/{TOPIC}/QUESTIONS.md");
    let after_ack = head_oid_hex(&repo);
    assert_eq!(
        read_head_blob(&repo, &after_ack, &questions_rel),
        question.as_bytes(),
        "ack's own commit must contain the question"
    );

    run_priority(TOPIC, project_root, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled())
        .expect("priority must succeed");

    let after_priority = head_oid_hex(&repo);
    assert_ne!(
        after_ack, after_priority,
        "priority must create its own commit"
    );

    let content = read_head_blob(&repo, &after_priority, &questions_rel);
    assert_eq!(
        content,
        question.as_bytes(),
        "the acked QUESTIONS.md content must still be present in HEAD after \
         `priority`; got: {:?}",
        String::from_utf8_lossy(&content)
    );
}

/// Companion to `cmd_ack_multiple_runs_idempotent`, covering the
/// property that test's comment used to (wrongly) claim to cover: that
/// the on-disk index is refreshed after EVERY commit-producing `ack`
/// in a session, not just the last one.
///
/// `cmd_ack_multiple_runs_idempotent` cannot exercise this — with no
/// edits between its three calls, every one of them is a `NoChanges`
/// no-op that never reaches the commit code the index-refresh guarantee
/// lives in. This test forces all three calls down the commit path
/// instead: a different PI file is edited before each of the three
/// runs, so each `ack` genuinely creates a new `pi-ack(...)` commit,
/// and cleanliness is asserted (and HEAD's advance checked) after
/// EVERY one — not only the last — so a fix that refreshes the on-disk
/// index on only some commit-producing calls is caught at the first
/// call it skips, not masked by a later call cleaning up after it.
#[test]
fn ack_leaves_repo_clean_after_each_of_several_commits() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = common::init_repo_with_main_commit(project_root);
    // `Active` start: no FSM/STATUS write of its own, so each run's
    // only pending file is the one edited immediately before it —
    // isolating each commit to a single-file `pi-ack` commit, same
    // shape as `ack_then_priority_preserves_acked_content` above.
    let topic_dir = scaffold_topic_on_main(&repo, project_root, TOPIC, TopicState::Active);

    let mut previous_head = head_oid_hex(&repo);

    for (name, content) in [
        ("INTENT.md", "# Brief\n\nrevision one\n"),
        ("INBOX.md", "# Inbox\n\n- item one\n"),
        ("QUESTIONS.md", "# Questions\n\n- question one\n"),
    ] {
        fs::write(topic_dir.join(name), content).unwrap();

        run_ack(TOPIC, project_root, OutputMode::Human, &ColorConfig::disabled())
            .unwrap_or_else(|e| panic!("ack must succeed while committing {name}: {e}"));

        let new_head = head_oid_hex(&repo);
        assert_ne!(
            previous_head, new_head,
            "editing {name} must produce a new commit, not a no-op — \
             a future change that silently stops committing must turn \
             this red"
        );
        common::assert_repo_clean_tracked(&repo, &format!("after ack committing {name}"));
        previous_head = new_head;
    }
}
