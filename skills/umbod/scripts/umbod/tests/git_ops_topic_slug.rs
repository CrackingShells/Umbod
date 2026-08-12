//! Four-state coverage for `git_ops::topic_slug_from_head`.
//!
//! `topic_slug_from_head` is the shared implementation absorbed from
//! the inline `shorthand().starts_with("topic/")` copy that used to
//! live in `validate::check_intent_write_protection` (umbod-matcher
//! leaf, resolution_helpers). It collapses four HEAD shapes into a
//! single `Option<String>`:
//!
//! - on a `topic/<slug>` branch → `Some(slug)`;
//! - on any other branch (including `main`) → `None`;
//! - detached HEAD → `None`;
//! - a repo with zero commits (`repo.head()` itself returns `Err`) →
//!   `None`.
//!
//! The zero-commit case is the one most likely to be silently skipped
//! (it needs a repo that was never committed to at all, not merely
//! "on a branch with no changes"), so it gets its own named test rather
//! than being folded into a table-driven helper.

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::topic_slug_from_head;

mod common;

use common::init_repo_with_main_commit;

/// Create local branch `topic/<slug>` off `repo`'s current `HEAD` and
/// switch `HEAD` to it. Distinct from the `checkout_topic_branch`
/// helper copies scattered across the suite (each of which is scoped
/// to its own file per `tests/cmd_begin_cycle.rs`'s doc comment) —
/// this file needs only the single-slug case, with no resume/re-cycle
/// concerns.
fn create_and_checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    repo.branch(&branch_name, &head_commit, false).unwrap();
    repo.set_head(&format!("refs/heads/{branch_name}")).unwrap();
}

#[test]
fn topic_slug_from_head_some_on_topic_branch() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    create_and_checkout_topic_branch(&repo, "alpha");

    assert_eq!(topic_slug_from_head(&repo), Some("alpha".to_owned()));
}

#[test]
fn topic_slug_from_head_none_on_main() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());

    // Fixture precondition: `init_repo_with_main_commit` leaves HEAD on
    // `main`, not any `topic/*` branch.
    assert_eq!(repo.head().unwrap().shorthand(), Some("main"));
    assert_eq!(topic_slug_from_head(&repo), None);
}

#[test]
fn topic_slug_from_head_none_detached() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    let oid = repo.head().unwrap().target().unwrap();
    repo.set_head_detached(oid).unwrap();

    // Fixture precondition: HEAD is detached, not on any branch ref.
    assert!(repo.head_detached().unwrap());
    assert_eq!(topic_slug_from_head(&repo), None);
}

#[test]
fn topic_slug_from_head_none_zero_commits() {
    let dir = tempdir().unwrap();
    // Deliberately NOT `init_repo_with_main_commit`: that fixture always
    // plants a seed commit. This test needs `repo.head()` itself to
    // return `Err` — the state most likely to be silently skipped.
    let repo = Repository::init(dir.path()).expect("init");

    // Fixture precondition: zero commits, HEAD is unborn.
    assert!(
        repo.head().is_err(),
        "fixture precondition: repo must have zero commits"
    );
    assert_eq!(topic_slug_from_head(&repo), None);
}
