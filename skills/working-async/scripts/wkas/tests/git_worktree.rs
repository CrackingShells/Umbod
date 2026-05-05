//! Integration tests for `git_ops` worktree + branch management (Step 1).
//!
//! Each test creates an isolated temp git repo via `tempfile::tempdir()`
//! plus `git2::Repository::init()`, plants an initial commit (libgit2
//! cannot create a branch from an unborn HEAD), and exercises the public
//! API. No test touches the host repo.

use std::fs;
use std::path::Path;
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use wkas::git_ops::{
    create_topic_branch, create_worktree, ensure_gitignore_entry, remove_worktree, worktree_path,
    GitOpsError,
};

/// Initialise a fresh repo in `dir` with one commit on `main`. Returns
/// the opened `Repository`.
fn init_repo_with_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");

    // Configure user.name/user.email locally so commit() succeeds without
    // depending on the host's global git config.
    let mut cfg = repo.config().expect("config");
    cfg.set_str("user.name", "wkas-test").unwrap();
    cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();

    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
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

/// Whether the `git` CLI is available on PATH; tests that shell out skip
/// gracefully when it is not (constrained CI sandboxes).
fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

#[test]
fn git_worktree_path_is_under_dot_wkas_worktrees() {
    let p = worktree_path(Path::new("/tmp/proj"), "my-topic");
    assert_eq!(p, Path::new("/tmp/proj/.wkas/worktrees/my-topic"));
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

#[test]
fn git_worktree_ensure_gitignore_entry_is_idempotent() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_commit(dir.path());
    let gi = dir.path().join(".gitignore");

    ensure_gitignore_entry(dir.path()).unwrap();
    let after_first = fs::read_to_string(&gi).unwrap();
    assert!(after_first.contains(".wkas/worktrees/"));

    ensure_gitignore_entry(dir.path()).unwrap();
    let after_second = fs::read_to_string(&gi).unwrap();
    assert_eq!(after_first, after_second, "second call must not duplicate");
}

#[test]
fn git_worktree_ensure_gitignore_entry_appends_to_existing() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_commit(dir.path());
    let gi = dir.path().join(".gitignore");
    fs::write(&gi, "node_modules/\n").unwrap();

    ensure_gitignore_entry(dir.path()).unwrap();
    let body = fs::read_to_string(&gi).unwrap();
    assert!(body.contains("node_modules/"));
    assert!(body.contains(".wkas/worktrees/"));
}

#[test]
fn git_worktree_create_and_remove_worktree() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    create_topic_branch(&repo, "wt-slug").unwrap();
    let path = create_worktree(&repo, "wt-slug").unwrap();
    assert!(path.is_dir(), "worktree dir should exist at {}", path.display());
    // Compare canonicalised paths because macOS resolves /var → /private/var
    // for tempdirs while our `worktree_path()` returns the un-canonicalised form.
    let path_canon = path.canonicalize().unwrap();
    let expected_canon = dir
        .path()
        .join(".wkas")
        .join("worktrees")
        .canonicalize()
        .unwrap();
    assert!(
        path_canon.starts_with(&expected_canon),
        "{} not under {}",
        path_canon.display(),
        expected_canon.display()
    );

    remove_worktree(&repo, "wt-slug").unwrap();
    // git worktree remove deletes the directory.
    assert!(!path.exists(), "worktree dir should be gone");
}

#[test]
fn git_worktree_remove_missing_is_noop() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());
    // No branch, no worktree — must return Ok.
    remove_worktree(&repo, "never-existed").unwrap();
}

#[test]
fn git_worktree_create_worktree_refuses_when_path_exists() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    create_topic_branch(&repo, "collide").unwrap();
    // Plant a directory at the would-be worktree path.
    let target = worktree_path(dir.path(), "collide");
    fs::create_dir_all(&target).unwrap();

    let err = create_worktree(&repo, "collide").unwrap_err();
    assert!(matches!(err, GitOpsError::Invalid(_)), "got: {err:?}");
}
