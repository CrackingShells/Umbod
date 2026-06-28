//! Pre-commit hook conflict + force-override path tests.
//!
//! These exercise the [`umbod::git_ops::install_precommit_hook`] library
//! API directly. Why the library and not the `umbod init` CLI surface?
//! The current CLI for `Init` only takes the topic slug — there is no
//! `--force-hook` flag (the `cargo_scaffold` step locked the surface
//! shape, and the unit-test layer in `git_hooks.rs` already covers the
//! `force=true` library contract). These tests expand that coverage by
//! asserting the conflict detection and force-overwrite behaviours
//! against an actually-`git`-initialised repo, the same shape `umbod
//! init` would observe in production.
//!
//! ### CLI-surface deviation
//!
//! The leaf spec talks about `umbod init --force-hook`. We test the
//! library entry point because that is the only surface the codebase
//! exposes for the force path today. A future leaf can add the global
//! flag if needed; the library API contract tested here is the
//! load-bearing invariant either way.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::{install_precommit_hook, HookInstallResult, HOOK_SENTINEL};

/// Initialise an empty git repo at `dir` (no commits, no config).
///
/// `install_precommit_hook` is a pure file-system operation and does
/// not need a `HEAD`, so we skip the boilerplate of staging an initial
/// commit.
fn init_empty_repo(dir: &Path) -> Repository {
    Repository::init(dir).expect("git init")
}

/// Path to `<project_root>/.git/hooks/pre-commit`.
fn hook_path(project_root: &Path) -> PathBuf {
    project_root.join(".git").join("hooks").join("pre-commit")
}

/// Body the test pre-writes to simulate a user-authored hook (no
/// `# umbod-managed` sentinel anywhere).
const FOREIGN_HOOK_BODY: &str = "#!/bin/sh\necho \"user hook\"\nexit 0\n";

#[test]
fn conflict_returns_requires_force_and_leaves_hook_untouched() {
    let dir = tempdir().expect("tempdir");
    let _repo = init_empty_repo(dir.path());

    let path = hook_path(dir.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, FOREIGN_HOOK_BODY).unwrap();
    // CAST: 0o755 is a fixed POSIX rwxr-xr-x mode constant; not
    // arithmetic, no truncation.
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();

    let outcome = install_precommit_hook(dir.path(), false).expect("install_precommit_hook");
    assert_eq!(outcome, HookInstallResult::ConflictRequiresForce);

    // The pre-existing foreign hook must still be on disk byte-for-byte.
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after, FOREIGN_HOOK_BODY,
        "foreign hook contents should be untouched on conflict"
    );
    assert!(
        !after.contains(HOOK_SENTINEL),
        "sentinel must NOT have been added to a foreign hook on conflict"
    );
}

#[test]
fn force_replaces_foreign_hook_with_managed_one() {
    let dir = tempdir().expect("tempdir");
    let _repo = init_empty_repo(dir.path());

    let path = hook_path(dir.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, FOREIGN_HOOK_BODY).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();

    // First with `force == false`, the conflict path must still trip
    // (precondition for the force-override behaviour we are about to
    // test): the foreign hook is detected as a conflict.
    let conflict =
        install_precommit_hook(dir.path(), false).expect("install_precommit_hook conflict probe");
    assert_eq!(conflict, HookInstallResult::ConflictRequiresForce);

    // Now retry with `force == true` — the API must overwrite and
    // report the dedicated `Overwritten` outcome so callers can warn
    // the PI that a hand-written hook was replaced.
    let overwritten =
        install_precommit_hook(dir.path(), true).expect("install_precommit_hook force");
    assert_eq!(overwritten, HookInstallResult::Overwritten);

    let after = fs::read_to_string(&path).unwrap();
    assert!(
        after.contains(HOOK_SENTINEL),
        "post-force hook must carry the umbod-managed sentinel: {after}"
    );
    assert!(
        after.contains("umbod validate"),
        "post-force hook must exec umbod validate: {after}"
    );
    assert!(
        !after.contains("user hook"),
        "post-force hook must not retain any foreign body fragment: {after}"
    );

    // Executable bits survive the rewrite.
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o111,
        0o111,
        "post-force hook missing executable bits: {mode:o}"
    );
}

#[test]
fn force_on_clean_repo_installs_fresh_hook() {
    // Sanity: when there is no existing hook at all, `force=true` is
    // simply equivalent to the normal install path. Documenting the
    // behavior matrix explicitly so future regressions surface here.
    let dir = tempdir().expect("tempdir");
    let _repo = init_empty_repo(dir.path());

    let outcome = install_precommit_hook(dir.path(), true).expect("install");
    assert_eq!(outcome, HookInstallResult::Installed);
    let body = fs::read_to_string(hook_path(dir.path())).unwrap();
    assert!(body.contains(HOOK_SENTINEL));
}
