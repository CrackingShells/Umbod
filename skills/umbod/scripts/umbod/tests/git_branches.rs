//! Integration tests for `git_ops` branch creation (post-A1).
//!
//! Pre-amendment-A1 this file also exercised worktree create/remove
//! and worktree-related `.gitignore` mutation; those APIs were dropped
//! in A1 (the runtime owns worktrees, not `umbod`). A separate
//! `crate::gitignore::ensure_gitignore_entries` helper now manages the
//! umbod-owned `.umbod/` rule for runtime-local state under
//! `<topic_root>/.umbod/` (ack marker, stall counter, `cycle.lock`);
//! see `tests/cmd_init.rs` for its coverage. This file now covers
//! only the surviving `create_topic_branch` surface.
//!
//! Each test creates an isolated temp git repo via `tempfile::tempdir()`
//! plus `git2::Repository::init()`, plants an initial commit (libgit2
//! cannot create a branch from an unborn HEAD), and exercises the public
//! API. No test touches the host repo.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::{create_topic_branch, GitOpsError};

/// Initialise a fresh repo in `dir` with one commit on `main`. Returns
/// the opened `Repository`.
fn init_repo_with_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");

    // Configure user.name/user.email locally so commit() succeeds without
    // depending on the host's global git config.
    let mut cfg = repo.config().expect("config");
    cfg.set_str("user.name", "umbod-test").unwrap();
    cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();

    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }

    // Ensure HEAD is on `main` (libgit2 default may be `master` on older versions).
    // We rename the current branch to `main` if needed. Capture the
    // current shorthand into an owned String so the immutable head
    // borrow ends before we take a mutable branch borrow on `repo`.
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

#[test]
fn git_worktree_create_topic_branch_off_main() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    create_topic_branch(&repo, "my-slug").unwrap();

    let branch = repo
        .find_branch("topic/my-slug", git2::BranchType::Local)
        .expect("branch should exist");
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();
    assert_eq!(branch.get().peel_to_commit().unwrap().id(), head_oid);
}

#[test]
fn git_worktree_create_topic_branch_refuses_existing() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    create_topic_branch(&repo, "dup").unwrap();
    let err = create_topic_branch(&repo, "dup").unwrap_err();
    assert!(matches!(err, GitOpsError::Invalid(_)), "got: {err:?}");
}

#[test]
fn git_worktree_create_topic_branch_refuses_dirty_tree() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    // Modify the tracked README without committing.
    fs::write(dir.path().join("README.md"), "modified\n").unwrap();

    let err = create_topic_branch(&repo, "fresh").unwrap_err();
    assert!(matches!(err, GitOpsError::Invalid(_)), "got: {err:?}");
}
