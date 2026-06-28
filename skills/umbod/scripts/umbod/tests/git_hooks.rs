//! Integration tests for `git_ops` pre-commit hook installer (Step 4).
//!
//! Verifies idempotency, conflict-with-foreign-hook refusal, force
//! overwrite, and that the installed hook is executable and contains
//! `umbod validate`.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::{install_precommit_hook, GitOpsError, HookInstallResult, HOOK_SENTINEL};

fn init_repo(dir: &Path) -> Repository {
    Repository::init(dir).expect("init")
}

fn hook_path(project_root: &Path) -> std::path::PathBuf {
    project_root.join(".git").join("hooks").join("pre-commit")
}

#[test]
fn git_hooks_install_when_absent_writes_managed_hook() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    let r = install_precommit_hook(dir.path(), false).unwrap();
    assert_eq!(r, HookInstallResult::Installed);

    let path = hook_path(dir.path());
    let body = fs::read_to_string(&path).unwrap();
    assert!(body.contains(HOOK_SENTINEL), "missing sentinel, got: {body}");
    assert!(body.contains("umbod validate"), "missing umbod validate: {body}");
    assert!(body.starts_with("#!/usr/bin/env bash"), "bad shebang: {body}");
}

#[cfg(unix)]
#[test]
fn git_hooks_install_sets_executable_bit_on_unix() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    install_precommit_hook(dir.path(), false).unwrap();
    let mode = fs::metadata(hook_path(dir.path())).unwrap().permissions().mode();
    // mode is platform u32; the executable bits we care about are 0o111.
    assert_eq!(mode & 0o111, 0o111, "missing executable bits: {mode:o}");
}

#[test]
fn git_hooks_install_idempotent_on_managed_hook() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    let first = install_precommit_hook(dir.path(), false).unwrap();
    assert_eq!(first, HookInstallResult::Installed);

    // Second invocation must be a no-op.
    let second = install_precommit_hook(dir.path(), false).unwrap();
    assert_eq!(second, HookInstallResult::Already);

    // And again, even with force=true (sentinel takes priority).
    let third = install_precommit_hook(dir.path(), true).unwrap();
    assert_eq!(third, HookInstallResult::Already);
}

#[test]
fn git_hooks_install_refuses_foreign_hook_without_force() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    let path = hook_path(dir.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let foreign = "#!/bin/sh\n# user-authored, no sentinel\necho hello\n";
    fs::write(&path, foreign).unwrap();

    let r = install_precommit_hook(dir.path(), false).unwrap();
    assert_eq!(r, HookInstallResult::ConflictRequiresForce);

    // Foreign hook must be untouched.
    let body = fs::read_to_string(&path).unwrap();
    assert_eq!(body, foreign);
}

#[test]
fn git_hooks_install_force_overwrites_foreign_hook() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    let path = hook_path(dir.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let foreign = "#!/bin/sh\n# user-authored, no sentinel\necho hello\n";
    fs::write(&path, foreign).unwrap();

    let r = install_precommit_hook(dir.path(), true).unwrap();
    assert_eq!(r, HookInstallResult::Overwritten);

    let body = fs::read_to_string(&path).unwrap();
    assert!(body.contains(HOOK_SENTINEL));
    assert!(body.contains("umbod validate"));
}

#[test]
fn git_hooks_install_errors_when_no_dot_git() {
    let dir = tempdir().unwrap();
    // No `git init`; project_root has no .git entry.
    let err = install_precommit_hook(dir.path(), false).unwrap_err();
    assert!(matches!(err, GitOpsError::Invalid(_)), "got: {err:?}");
}

#[test]
fn git_hooks_install_creates_hooks_dir_if_missing() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());

    // Remove the hooks directory git created.
    let hooks_dir = dir.path().join(".git").join("hooks");
    if hooks_dir.exists() {
        fs::remove_dir_all(&hooks_dir).unwrap();
    }

    let r = install_precommit_hook(dir.path(), false).unwrap();
    assert_eq!(r, HookInstallResult::Installed);
    assert!(hooks_dir.is_dir());
    assert!(hook_path(dir.path()).is_file());
}
