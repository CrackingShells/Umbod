//! Checkout-safety integration tests (git_checkout_safety leaf).
//!
//! Two invariants, both about git state that umbod must not damage:
//!
//! 1. The `begin-cycle` PI-branch sync never discards uncommitted tracked
//!    edits, even when HEAD is already on `topic/<slug>` (the case in which
//!    `checkout_branch` short-circuits before its own dirty-tree gate).
//! 2. No umbod command moves or checks out a branch that is checked out in
//!    another worktree of the same repository.
//!
//! Fixtures are built with libgit2 only (linked worktrees via
//! `Repository::worktree`), so none of these tests needs the `git` CLI.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::{tempdir, TempDir};
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::cycles::cycle_dir_path;
use umbod::git_ops::{checkout_branch, merge_no_ff, CheckoutBlock, MergeOptions};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

// --- fixtures ---------------------------------------------------------------

/// Scaffold `__threads__/<slug>/` plus a tracked `notes.txt` and the
/// `.umbod/` gitignore, then commit everything on `main`.
fn scaffold_and_commit(root: &Path, slug: &str) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: per-cycle\n\
         stall_threshold: 3\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    fs::write(root.join("notes.txt"), "committed notes\n").unwrap();
    common::write_gitignore(root, &[]);
    common::commit_workdir(root, "test: scaffold topic for fixture");
}

/// Create `topic/<slug>` at the current tip of `main` WITHOUT touching HEAD.
fn create_topic_branch_at_main(repo: &Repository, slug: &str) {
    let tip = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch(&format!("topic/{slug}"), &tip, false).unwrap();
}

/// Point HEAD (and the working tree, which is identical) at `topic/<slug>`.
fn switch_to_topic(repo: &Repository, slug: &str) {
    repo.set_head(&format!("refs/heads/topic/{slug}")).unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
}

/// Point HEAD (and the working tree) back at `main`.
fn switch_to_main(repo: &Repository) {
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
}

/// Advance `branch` by one commit that rewrites the top-level `path`,
/// via ref manipulation only: HEAD, index and working tree are untouched.
fn advance_branch_without_checkout(repo: &Repository, branch: &str, path: &str, bytes: &[u8]) {
    let ref_name = format!("refs/heads/{branch}");
    let tip = repo.find_reference(&ref_name).unwrap().peel_to_commit().unwrap();
    let base_tree = tip.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
    let blob = repo.blob(bytes).unwrap();
    builder.insert(path, blob, 0o100_644).unwrap();
    let tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let oid = repo
        .commit(None, &sig, &sig, "main: advance", &tree, &[&tip])
        .unwrap();
    repo.find_reference(&ref_name)
        .unwrap()
        .set_target(oid, "test: advance without checkout")
        .unwrap();
}

fn tip(repo: &Repository, branch: &str) -> git2::Oid {
    repo.find_reference(&format!("refs/heads/{branch}"))
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
}

/// Add a linked worktree named `name` with `branch` checked out in it.
/// Returns the tempdir that owns it (keep alive) and the worktree path.
fn add_linked_worktree(repo: &Repository, name: &str, branch: &str) -> (TempDir, PathBuf) {
    let parent = tempdir().unwrap();
    let wt_path = parent.path().join(name);
    let branch_ref = repo
        .find_branch(branch, git2::BranchType::Local)
        .unwrap()
        .into_reference();
    let mut opts = git2::WorktreeAddOptions::new();
    opts.reference(Some(&branch_ref));
    repo.worktree(name, &wt_path, Some(&opts)).unwrap();
    (parent, wt_path)
}

fn color() -> ColorConfig {
    ColorConfig::disabled()
}

fn author_worklog(root: &Path, slug: &str, cycle_n: u32) {
    let topic = enumerate_topics(root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .unwrap();
    let path = cycle_dir_path(&topic, cycle_n).join("WORKLOG.md");
    let mut content = fs::read_to_string(&path).unwrap_or_default();
    content.push_str("\nAuthored by the checkout-safety fixture.\n");
    fs::write(&path, content).unwrap();
}

fn finish_args(slug: &str) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    }
}

// --- begin-cycle sync -------------------------------------------------------

/// HEAD is already on `topic/alpha`, `main` is ahead, and a tracked file the
/// PI-branch change also rewrites holds an uncommitted edit. `checkout_branch`
/// no-ops here (HEAD already on target), so nothing used to gate the sync,
/// and the fast-forward's force checkout overwrote the edit.
#[test]
fn begin_cycle_sync_refuses_dirty_tracked_tree() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    switch_to_topic(&repo, "alpha");
    advance_branch_without_checkout(&repo, "main", "notes.txt", b"main rewrote notes\n");

    let local_edit = "uncommitted local edit\n";
    fs::write(dir.path().join("notes.txt"), local_edit).unwrap();
    let topic_before = tip(&repo, "topic/alpha");
    let main_before = tip(&repo, "main");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &color())
        .expect_err("begin-cycle must refuse a dirty tracked tree");
    common::expect_refused(&err);
    let text = format!("{err:#}");
    assert!(text.contains("notes.txt"), "the refusal must name the dirty path, got: {text}");
    // Facts only: no remedy and no umbod command in the refusal.
    for remedy in ["stash", "re-run", "then run", "umbod "] {
        assert!(!text.contains(remedy), "refusal must not prescribe `{remedy}`, got: {text}");
    }

    assert_eq!(
        fs::read_to_string(dir.path().join("notes.txt")).unwrap(),
        local_edit,
        "the uncommitted edit must survive byte-for-byte"
    );
    assert_eq!(tip(&repo, "topic/alpha"), topic_before, "topic ref must not move");
    assert_eq!(tip(&repo, "main"), main_before, "PI ref must not move");
    assert!(
        !dir.path().join("__threads__/alpha/cycles").exists(),
        "a refused begin-cycle must not create a cycle directory"
    );
}

// --- finish-cycle preflight (linked-worktree side) --------------------------

/// The worker runs in a linked worktree on `topic/alpha`; the primary
/// worktree has `main` checked out. Merging back would move `main` under the
/// primary's feet, so finish-cycle must refuse before it writes anything.
#[test]
fn finish_cycle_refuses_pi_branch_checked_out_elsewhere() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    let (_wt_owner, wt_path) = add_linked_worktree(&repo, "worker", "topic/alpha");

    run_begin_cycle(&wt_path, "alpha", false, false, OutputMode::Human, &color())
        .expect("begin-cycle in the linked worktree must succeed");
    author_worklog(&wt_path, "alpha", 0);

    let main_before = tip(&repo, "main");
    let topic_before = tip(&repo, "topic/alpha");

    let err = run_finish_cycle(&finish_args("alpha"), &wt_path)
        .expect_err("finish-cycle must refuse while the PI branch is checked out elsewhere");
    common::expect_refused(&err);
    let primary = fs::canonicalize(dir.path()).unwrap();
    assert!(
        format!("{err:#}").contains(&primary.display().to_string()),
        "the refusal must name the primary worktree path `{}`, got: {err:#}",
        primary.display()
    );

    let topic = enumerate_topics(&wt_path)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    assert!(!cycle_dir.join("HANDOFF.md").exists(), "no HANDOFF.md may be written");
    assert!(!cycle_dir.join("ARTIFACTS.md").exists(), "no ARTIFACTS.md may be written");
    assert_eq!(tip(&repo, "main"), main_before, "PI ref must not move");
    assert_eq!(tip(&repo, "topic/alpha"), topic_before, "topic ref must not move");
}

// --- primary side -----------------------------------------------------------

/// From the primary worktree, switching to a branch that a linked worktree
/// holds would put one branch in two worktrees.
#[test]
fn checkout_refuses_branch_checked_out_in_linked_worktree() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    let (_wt_owner, wt_path) = add_linked_worktree(&repo, "worker", "topic/alpha");

    let result = checkout_branch(&repo, "topic/alpha").expect("must not error outright");
    assert_eq!(
        result,
        Err(CheckoutBlock::CheckedOutElsewhere {
            path: fs::canonicalize(&wt_path).unwrap()
        }),
        "checkout of a branch held by a linked worktree must be blocked"
    );
    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "HEAD must not move off `main`"
    );
}

/// The same refusal reached through the command: `begin-cycle` run from the
/// primary worktree while `topic/alpha` is held by a linked worktree.
#[test]
fn begin_cycle_refuses_topic_branch_checked_out_elsewhere() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    let (_wt_owner, wt_path) = add_linked_worktree(&repo, "worker", "topic/alpha");
    let topic_before = tip(&repo, "topic/alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &color())
        .expect_err("begin-cycle must refuse a topic branch held by another worktree");
    common::expect_refused(&err);
    let linked = fs::canonicalize(&wt_path).unwrap();
    assert!(
        format!("{err:#}").contains(&linked.display().to_string()),
        "the refusal must name the linked worktree path `{}`, got: {err:#}",
        linked.display()
    );
    assert_eq!(repo.head().unwrap().shorthand(), Some("main"));
    assert_eq!(tip(&repo, "topic/alpha"), topic_before);
}

/// `merge_no_ff` into a branch held by another worktree would move that
/// worktree's branch under it; it must refuse before touching the ref.
#[test]
fn merge_no_ff_refuses_into_branch_checked_out_in_linked_worktree() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    // `main` is ahead of the topic branch, which a linked worktree holds.
    advance_branch_without_checkout(&repo, "main", "notes.txt", b"main rewrote notes\n");
    let (_wt_owner, _wt_path) = add_linked_worktree(&repo, "worker", "topic/alpha");
    let topic_before = tip(&repo, "topic/alpha");

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let result = merge_no_ff(
        &repo,
        "main",
        "topic/alpha",
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: None,
        },
        &sig,
    );
    assert!(
        result.is_err(),
        "merging into a branch held by a linked worktree must be refused, got {result:?}"
    );
    assert_eq!(tip(&repo, "topic/alpha"), topic_before, "the held branch must not move");
}

/// Primary-side `finish-cycle`: the worker sits in the primary worktree on
/// `topic/alpha`, and the PI works in a linked worktree that holds `main`.
#[test]
fn finish_cycle_refuses_pi_branch_held_by_linked_worktree() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    switch_to_topic(&repo, "alpha");
    // HEAD left `main`, so a linked worktree may now hold it.
    let (_wt_owner, wt_path) = add_linked_worktree(&repo, "pi", "main");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &color())
        .expect("begin-cycle in the primary worktree must succeed");
    author_worklog(dir.path(), "alpha", 0);
    let main_before = tip(&repo, "main");
    let topic_before = tip(&repo, "topic/alpha");

    let err = run_finish_cycle(&finish_args("alpha"), dir.path())
        .expect_err("finish-cycle must refuse while the PI branch is held by a linked worktree");
    common::expect_refused(&err);
    let linked = fs::canonicalize(&wt_path).unwrap();
    assert!(
        format!("{err:#}").contains(&linked.display().to_string()),
        "the refusal must name the linked worktree path `{}`, got: {err:#}",
        linked.display()
    );
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert!(!cycle_dir_path(&topic, 0).join("HANDOFF.md").exists());
    assert_eq!(tip(&repo, "main"), main_before, "PI ref must not move");
    assert_eq!(tip(&repo, "topic/alpha"), topic_before, "topic ref must not move");
}

/// A linked worktree whose directory is gone is a stale registration, not a
/// holder: it names no usable path and must not block the branch forever.
#[test]
fn checkout_ignores_linked_worktree_whose_directory_is_gone() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    let (_wt_owner, wt_path) = add_linked_worktree(&repo, "worker", "topic/alpha");
    fs::remove_dir_all(&wt_path).unwrap();

    let result = checkout_branch(&repo, "topic/alpha");
    // libgit2 itself still refuses `set_head` for a registered worktree, so
    // the outcome here is an outer error or success, never the typed block.
    assert!(
        !matches!(result, Ok(Err(CheckoutBlock::CheckedOutElsewhere { .. }))),
        "a stale worktree registration must not be reported as a holder, got {result:?}"
    );
}

// --- safe-checkout collision with an untracked file -------------------------

/// HEAD is on `main`; `topic/alpha` tracks `t.md`, which `main` lacks; an
/// untracked local `t.md` sits in the way. The safe checkout in
/// `checkout_branch` fails with a libgit2 conflict before any move. That
/// is a refusal (exit 7) naming the colliding path, not an internal error.
#[test]
fn begin_cycle_refuses_untracked_file_colliding_with_topic_checkout() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_and_commit(dir.path(), "alpha");
    create_topic_branch_at_main(&repo, "alpha");
    // Give the topic branch a tracked `t.md`, then return to `main`.
    switch_to_topic(&repo, "alpha");
    fs::write(dir.path().join("t.md"), "tracked on topic\n").unwrap();
    common::commit_workdir(dir.path(), "test: topic adds t.md");
    switch_to_main(&repo);
    assert!(!dir.path().join("t.md").exists(), "precondition: main lacks t.md");

    let local = "untracked local t.md\n";
    fs::write(dir.path().join("t.md"), local).unwrap();
    let main_before = tip(&repo, "main");
    let topic_before = tip(&repo, "topic/alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &color())
        .expect_err("begin-cycle must refuse when an untracked file blocks the checkout");
    common::expect_refused(&err);
    let text = format!("{err:#}");
    assert!(text.contains("t.md"), "the refusal must name the colliding path, got: {text}");
    for remedy in ["stash", "re-run", "then run", "umbod "] {
        assert!(!text.contains(remedy), "refusal must not prescribe `{remedy}`, got: {text}");
    }

    assert_eq!(fs::read_to_string(dir.path().join("t.md")).unwrap(), local);
    assert_eq!(repo.head().unwrap().shorthand(), Some("main"), "HEAD must not move");
    assert_eq!(tip(&repo, "main"), main_before);
    assert_eq!(tip(&repo, "topic/alpha"), topic_before);
}
