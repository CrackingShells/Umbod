//! End-to-end pre-commit hook integration test.
//!
//! These tests stand up a real git repository in a tempdir, run
//! [`wkas::commands::pi::init::run_init`], and then drive `git commit`
//! through the standard `git` CLI so that the pre-commit hook installed
//! by `wkas init` actually fires. The hook's body is `exec wkas
//! validate`; tempdirs do not have `wkas` on `PATH`, so we drop a tiny
//! shell shim into a temp `bin/` directory that re-execs the
//! Cargo-built test binary (`CARGO_BIN_EXE_wkas`) and prepend that
//! directory to the child `git`'s `PATH`.
//!
//! Each test is `#[cfg_attr(not(unix), ignore)]` because the hook is a
//! shell script. On Windows Git for Windows ships its own `sh.exe`
//! shim; testing that path requires CI infrastructure we do not have.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::{tempdir, TempDir};
use wkas::commands::pi::init::run_init;
use wkas::cycles::{compute_cycle_dir_hash, store_cycle_hash};
use wkas::git_ops::{tag_cycle, HOOK_SENTINEL};

// ---------------------------------------------------------------------------
// Shared fixture helpers
// ---------------------------------------------------------------------------

/// Initialise a repo at `dir` with a `main` branch and one initial
/// commit so `wkas init` has a `HEAD` to branch off of.
fn init_repo_with_main_commit(dir: &Path) {
    let repo = Repository::init(dir).expect("init repo");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "wkas-test").unwrap();
        cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    let mut idx = repo.index().expect("index");
    idx.add_path(Path::new("README.md")).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    // Rename the auto-created branch to `main` if git defaulted to
    // `master`. `wkas init` does not depend on the branch name but the
    // test assertions read more naturally with a known starting branch.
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
}

/// Owns a tempdir with a single `wkas` shim script chmod 0755.
///
/// The shim forwards every argument to the Cargo-built `wkas` binary
/// path captured at compile time via `CARGO_BIN_EXE_wkas`, so that when
/// the pre-commit hook runs `exec wkas validate`, it lands in the
/// release-built test binary rather than searching the user's `PATH`.
struct WkasShim {
    /// Tempdir holding the `bin/wkas` shim. Kept alive for the test's
    /// duration via field ownership.
    _dir: TempDir,
    /// Absolute path to the `bin/` directory containing the shim.
    bin_dir: PathBuf,
}

impl WkasShim {
    /// Build a fresh shim tempdir.
    ///
    /// # Errors
    ///
    /// Panics on any I/O failure — only used in tests where panics are
    /// the appropriate failure mode.
    fn new() -> Self {
        let dir = tempdir().expect("tempdir for wkas shim");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("mkdir bin");
        // CARGO_BIN_EXE_<name> is set by Cargo when building integration
        // tests; this expands to the release-mode wkas binary path.
        let wkas_bin = env!("CARGO_BIN_EXE_wkas");
        let shim_path = bin_dir.join("wkas");
        // The shim re-execs the absolute test binary so a child `git`
        // invocation that puts `bin_dir` first in PATH still runs OUR
        // wkas, not whatever the developer has globally installed.
        let shim_body = format!("#!/usr/bin/env bash\nexec \"{wkas_bin}\" \"$@\"\n");
        fs::write(&shim_path, shim_body).expect("write wkas shim");
        // CAST: 0o755 is a fixed POSIX mode constant (rwxr-xr-x); not
        // arithmetic, no truncation.
        let mut perms = fs::metadata(&shim_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&shim_path, perms).unwrap();
        Self { _dir: dir, bin_dir }
    }

    /// Return a `PATH` value with `bin_dir` prepended to the existing
    /// host `PATH`. The hook's `wkas validate` lookup will hit our shim
    /// first because the prepended directory wins.
    fn path_with_shim(&self) -> String {
        let host_path = std::env::var_os("PATH").unwrap_or_default();
        // BORROW: `bin_dir` is a `PathBuf` field; `display` returns a
        // borrowed view we format into a fresh `String`.
        let prefix = self.bin_dir.display().to_string();
        match host_path.to_str() {
            Some(s) => format!("{prefix}:{s}"),
            None => prefix,
        }
    }
}

/// Run `git <args>` inside `cwd` with the shim's `PATH` injected and
/// committer identity defaults set (so commits succeed even when the
/// host has no `user.name`/`user.email`).
///
/// Returns the captured `Output` regardless of exit status; tests
/// assert on `.status.success()` themselves so they can distinguish the
/// "hook blocked the commit" failure from a setup failure.
fn run_git(cwd: &Path, shim: &WkasShim, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("PATH", shim.path_with_shim())
        .env("GIT_AUTHOR_NAME", "wkas-test")
        .env("GIT_AUTHOR_EMAIL", "wkas-test@invalid.local")
        .env("GIT_COMMITTER_NAME", "wkas-test")
        .env("GIT_COMMITTER_EMAIL", "wkas-test@invalid.local")
        .output()
        .expect("spawn git")
}

/// Set up a repo, run `wkas init <slug>`, check out `topic/<slug>`, and
/// return the `(project_root_tempdir, project_root_path, shim)` triple
/// every test starts from.
///
/// Post-amendment-A1 `wkas init` no longer creates `.wkas/worktrees/`;
/// the runtime owns worktree creation. The `git commit` invocations
/// these tests drive run against the project root with `HEAD` on the
/// `topic/<slug>` branch (the runtime emulates this checkout step
/// before spawning a cycle agent). The pre-commit hook still lives at
/// `<project_root>/.git/hooks/pre-commit` regardless of the post-A1
/// layout — there is exactly one hook per project.
fn setup_initialised(slug: &str) -> (TempDir, PathBuf, WkasShim) {
    let dir = tempdir().expect("tempdir for project");
    init_repo_with_main_commit(dir.path());
    run_init(slug, dir.path(), false).expect("wkas init must succeed");
    // Switch `HEAD` onto `topic/<slug>` so subsequent `git commit`
    // invocations land on the topic branch, matching what the runtime
    // does in production before handing the worktree to a cycle agent.
    let repo = Repository::open(dir.path()).expect("open project repo");
    let branch_ref = format!("refs/heads/topic/{slug}");
    repo.set_head(&branch_ref).expect("set HEAD to topic branch");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout topic branch");
    drop(repo);
    let project_root = dir.path().to_path_buf();
    let shim = WkasShim::new();
    (dir, project_root, shim)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn precommit_hook_exists_with_sentinel_and_executable_bit() {
    let (project_dir, _wt, _shim) = setup_initialised("test-topic");
    let hook = project_dir
        .path()
        .join(".git")
        .join("hooks")
        .join("pre-commit");
    assert!(hook.is_file(), "hook missing at {}", hook.display());
    let body = fs::read_to_string(&hook).unwrap();
    assert!(
        body.contains(HOOK_SENTINEL),
        "missing wkas-managed sentinel: {body}"
    );
    assert!(
        body.contains("wkas validate"),
        "hook does not exec wkas validate: {body}"
    );
    let mode = fs::metadata(&hook).unwrap().permissions().mode();
    // Mask off file-type bits (S_IFMT); we only care about the perm
    // triplet, and `0o755` includes `0o111` (executable).
    assert_eq!(
        mode & 0o111,
        0o111,
        "hook missing executable bits: mode={mode:o}"
    );
}

#[test]
fn clean_commit_passes_through_hook() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // Append a body line to INTENT.md inside the worktree. INTENT.md
    // already has the scaffold header from `wkas init`; we add a real
    // brief line so the file is non-empty (which validate requires).
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    body.push_str("Real PI brief: ship the test.\n");
    fs::write(&intent, body).unwrap();

    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/INTENT.md"]);
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );
    let commit = run_git(&wt, &shim, &["commit", "-m", "test: clean commit"]);
    assert!(
        commit.status.success(),
        "clean commit should succeed; stderr: {}",
        String::from_utf8_lossy(&commit.stderr)
    );
}

#[test]
fn bad_status_blocks_commit_then_restored_status_passes() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");
    let status_path = wt.join("__threads__").join("test-topic").join("STATUS.md");

    // Snapshot the original STATUS body so we can restore it later.
    let original = fs::read_to_string(&status_path).unwrap();

    // Replace the `state: active` line with an invalid enum value.
    // `parse_status` rejects anything outside the closed taxonomy, so
    // validate flags `status-frontmatter-schema`.
    let corrupted = original.replace("state: active", "state: bogus-not-a-real-state");
    assert_ne!(original, corrupted, "replacement must change content");
    fs::write(&status_path, &corrupted).unwrap();

    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/STATUS.md"]);
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );
    let commit = run_git(&wt, &shim, &["commit", "-m", "should fail"]);
    assert!(
        !commit.status.success(),
        "commit should be rejected by hook; stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    // The hook surfaces wkas validate's stderr/stdout. The validation
    // taxonomy emits the kebab code `status-frontmatter-schema` which
    // pre-commit's stderr passthrough preserves.
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(
        combined.contains("status-frontmatter-schema") || combined.contains("STATUS"),
        "hook stderr should mention the validation failure; got: {combined}"
    );

    // Restore STATUS to the valid original AND make some other tracked
    // change so `git commit` has something non-empty to record. Without
    // a real diff git would otherwise refuse with "nothing to commit"
    // even though the hook itself would pass — we want the assertion to
    // exercise the hook's success path, not git's empty-commit guard.
    fs::write(&status_path, original).unwrap();
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut intent_body = fs::read_to_string(&intent).unwrap();
    intent_body.push_str("Brief addendum after STATUS restore.\n");
    fs::write(&intent, intent_body).unwrap();
    let add2 = run_git(&wt, &shim, &["add", "__threads__/test-topic/"]);
    assert!(add2.status.success());
    let commit2 = run_git(&wt, &shim, &["commit", "-m", "test: restore STATUS"]);
    assert!(
        commit2.status.success(),
        "clean restored commit should pass; stderr: {}",
        String::from_utf8_lossy(&commit2.stderr)
    );
}

// ---------------------------------------------------------------------------
// Policy change: the pre-commit hook no longer rejects mid-cycle commits
// on a `topic/<slug>` branch. An *open* `cycles/cycle-NNN/` directory
// (the working state of a cycle between `begin-cycle` and `finish-cycle`)
// is structurally untagged until `finish-cycle` stamps `cycle/<slug>/N`,
// so the old `check_orphan_cycles` invariant — "every on-disk cycle dir
// must have its tag" — fired on every legitimate mid-cycle commit and
// forced `--no-verify`. The check was relocated to `wkas wake` (one-line
// advisory) and `wkas begin-cycle` (refuse-on-orphan-without-resume);
// the hook itself no longer fights the legitimate working shape.
//
// The two tests below codify the inverted invariant: the hook MUST let
// a mid-cycle commit through, and an untagged `cycle-NNN/` directory on
// `topic/<slug>` MUST NOT cause the hook to reject the commit.
// ---------------------------------------------------------------------------

#[test]
fn orphan_cycle_dir_does_not_block_commit_on_topic() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // Author a real INTENT body so validate's `check_intent_present`
    // passes (an empty INTENT.md is still a hard fail under the new
    // hook surface; that invariant is unrelated to the orphan policy).
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    body.push_str("Real PI brief: ship the test.\n");
    fs::write(&intent, body).unwrap();

    // Create a hand-written `cycles/cycle-000/` directory — the exact
    // shape `begin-cycle` produces before `finish-cycle` stamps the tag.
    // Pre-redesign this shape was rejected; post-redesign it is the
    // legitimate working state and must pass the hook.
    let cycles_dir = wt.join("__threads__").join("test-topic").join("cycles");
    let cycle_000 = cycles_dir.join("cycle-000");
    fs::create_dir_all(&cycle_000).unwrap();
    fs::write(
        cycle_000.join("HANDOFF.md"),
        "---\ncycle: 0\ntopic: test-topic\n---\n# in-progress\n",
    )
    .unwrap();
    fs::write(cycle_000.join("ARTIFACTS.md"), "# Artifacts\n").unwrap();
    fs::write(cycle_000.join("WORKLOG.md"), "# Worklog\n").unwrap();

    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/"]);
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );
    let commit = run_git(&wt, &shim, &["commit", "-m", "test: mid-cycle commit shape"]);
    assert!(
        commit.status.success(),
        "untagged cycle-000 must NOT block the commit (policy reversed); \
         stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(
        !combined.contains("orphan-cycle-dir"),
        "hook must not flag orphan-cycle-dir anymore; got: {combined}"
    );
}

#[test]
fn mid_cycle_commit_on_topic_branch_passes_through_hook() {
    // Companion to the test above: exercises the most common
    // mid-cycle write shape — append to WORKLOG.md inside an open,
    // untagged `cycle-NNN/`. Pre-redesign the hook rejected this with
    // `orphan-cycle-dir` because the tag is not yet stamped; the
    // failure forced contributors to `--no-verify`. Post-redesign the
    // hook lets the commit through, and the orphan predicate fires
    // only at `wake` (as an advisory) or at `begin-cycle` (as a
    // resume-required refusal).
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // Same INTENT prep as above so the run is comparable.
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    body.push_str("Real PI brief: ship the test.\n");
    fs::write(&intent, body).unwrap();

    // Build an in-progress cycle-000 dir (untagged, by construction).
    let cycle_000 = wt
        .join("__threads__")
        .join("test-topic")
        .join("cycles")
        .join("cycle-000");
    fs::create_dir_all(&cycle_000).unwrap();
    fs::write(
        cycle_000.join("HANDOFF.md"),
        "---\ncycle: 0\ntopic: test-topic\n---\n# in-progress\n",
    )
    .unwrap();
    fs::write(cycle_000.join("ARTIFACTS.md"), "# Artifacts\n").unwrap();
    fs::write(
        cycle_000.join("WORKLOG.md"),
        "# Worklog\n\n- 12:00 start\n",
    )
    .unwrap();

    // Stage the in-progress cycle dir plus the INTENT brief.
    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/"]);
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    // Drive the commit through the real installed hook.
    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "wkas: mid-cycle WORKLOG progress"],
    );
    assert!(
        commit.status.success(),
        "mid-cycle commit on topic branch must pass the hook; \
         stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
}

// ---------------------------------------------------------------------------
// Step 2: tagged-cycle staging guard.
// The new `check_staged_paths_against_tagged_cycles` rejects any path
// staged under a *tagged* cycle dir at commit time. Tagged cycles are
// immutable per protocol (`folder-spec.md` §8 / §2 role asymmetry).
// ---------------------------------------------------------------------------

/// Build, commit, and tag a sealed cycle-NNN dir on the current branch.
///
/// Used by Step 2's tagged-cycle tests to fabricate the post-finalize
/// shape (cycle dir + lightweight `cycle/<slug>/<NNN>` tag + stored hash
/// at `refs/wkas/cycle-hashes/<slug>/<NNN>`) without driving
/// `wkas finish-cycle` end-to-end (which would entail a real signal
/// classification, INTENT snapshot, etc. — out of scope for hook tests).
fn seal_cycle(wt: &Path, shim: &WkasShim, slug: &str, n: u32) {
    let cycle_dir = wt
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{n:03}"));
    fs::create_dir_all(&cycle_dir).unwrap();
    // Minimal trio of files — `compute_cycle_dir_hash` digests every
    // file under the dir so any deterministic content suffices.
    fs::write(
        cycle_dir.join("HANDOFF.md"),
        format!("---\ncycle: {n}\ntopic: {slug}\n---\n# sealed\n"),
    )
    .unwrap();
    fs::write(cycle_dir.join("ARTIFACTS.md"), "# Artifacts\n").unwrap();
    fs::write(cycle_dir.join("WORKLOG.md"), "# Worklog\n- 09:00 done\n").unwrap();

    // Author INTENT body so the commit passes the hook's
    // `check_intent_present`. This is also what `setup_initialised`
    // implicitly leaves empty post-`wkas init`.
    let intent = wt.join("__threads__").join(slug).join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    if !body.contains("Real PI brief") {
        body.push_str("Real PI brief: ship the test.\n");
        fs::write(&intent, body).unwrap();
    }

    // Stage and commit through the hook so the cycle dir is a real
    // committed tree on the topic branch.
    let add = run_git(wt, shim, &["add", "__threads__/"]);
    assert!(
        add.status.success(),
        "seal_cycle: git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );
    let commit = run_git(
        wt,
        shim,
        &["commit", "-m", &format!("test: seal cycle-{n:03}")],
    );
    assert!(
        commit.status.success(),
        "seal_cycle: commit must pass; stderr: {}",
        String::from_utf8_lossy(&commit.stderr)
    );

    // Tag the cycle and store the digest so the post-hoc immutability
    // check does NOT also fire on tests that only care about the
    // staging-time check.
    let repo = Repository::open(wt).expect("open repo for tag");
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, slug, n, head_oid).expect("tag the sealed cycle");
    let digest = compute_cycle_dir_hash(&cycle_dir).expect("hash cycle dir");
    store_cycle_hash(&repo, slug, n, &digest).expect("store cycle hash");
}

#[test]
fn staging_modification_to_tagged_cycle_rejects() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");
    seal_cycle(&wt, &shim, "test-topic", 0);

    // Modify a file inside the (now tagged) cycle dir and stage it.
    let worklog = wt
        .join("__threads__")
        .join("test-topic")
        .join("cycles")
        .join("cycle-000")
        .join("WORKLOG.md");
    let mut body = fs::read_to_string(&worklog).unwrap();
    body.push_str("- 17:00 rewrite history\n");
    fs::write(&worklog, body).unwrap();

    let add = run_git(
        &wt,
        &shim,
        &[
            "add",
            "__threads__/test-topic/cycles/cycle-000/WORKLOG.md",
        ],
    );
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "test: should be rejected"],
    );
    assert!(
        !commit.status.success(),
        "staging a modification under a tagged cycle dir must be rejected; \
         stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(
        combined.contains("tagged-cycle-staged"),
        "hook should surface `tagged-cycle-staged` code; got: {combined}"
    );
    assert!(
        combined.contains("WORKLOG.md")
            || combined.contains("cycle-000"),
        "diagnostic should name the offending path; got: {combined}"
    );
}

#[test]
fn staging_new_file_under_tagged_cycle_rejects() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");
    seal_cycle(&wt, &shim, "test-topic", 0);

    // Add a *new* file under the tagged cycle dir.
    let new_path = wt
        .join("__threads__")
        .join("test-topic")
        .join("cycles")
        .join("cycle-000")
        .join("NOTES.md");
    fs::write(&new_path, "smuggled note\n").unwrap();

    let add = run_git(
        &wt,
        &shim,
        &[
            "add",
            "__threads__/test-topic/cycles/cycle-000/NOTES.md",
        ],
    );
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "test: new file under tagged cycle"],
    );
    assert!(
        !commit.status.success(),
        "staging a new file under a tagged cycle dir must be rejected; \
         stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(
        combined.contains("tagged-cycle-staged"),
        "hook should surface `tagged-cycle-staged` code; got: {combined}"
    );
    assert!(
        combined.contains("NOTES.md") || combined.contains("cycle-000"),
        "diagnostic should name the offending path; got: {combined}"
    );
}
