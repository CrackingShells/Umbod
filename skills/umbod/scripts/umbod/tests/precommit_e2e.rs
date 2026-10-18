//! End-to-end pre-commit hook integration test.
//!
//! These tests stand up a real git repository in a tempdir, run
//! [`umbod::commands::pi::init::run_init`], and then drive `git commit`
//! through the standard `git` CLI so that the pre-commit hook installed
//! by `umbod init` actually fires. The hook's body is `exec umbod
//! validate`; tempdirs do not have `umbod` on `PATH`, so we drop a tiny
//! shell shim into a temp `bin/` directory that re-execs the
//! Cargo-built test binary (`CARGO_BIN_EXE_umbod`) and prepend that
//! directory to the child `git`'s `PATH`.
//!
//! Each test is `#[cfg_attr(not(unix), ignore)]` because the hook is a
//! shell script. On Windows Git for Windows ships its own `sh.exe`
//! shim; testing that path requires CI infrastructure we do not have.

#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::{tempdir, TempDir};
use umbod::cli::OutputMode;
use umbod::commands::pi::init::run_init;
use umbod::cycles::{compute_cycle_dir_hash, store_cycle_hash_compat as store_cycle_hash};
use umbod::git_ops::{tag_cycle, HOOK_SENTINEL};
use umbod::ux::color::ColorConfig;

// ---------------------------------------------------------------------------
// Shared fixture helpers
// ---------------------------------------------------------------------------

/// Initialise a repo at `dir` with a `main` branch and one initial
/// commit so `umbod init` has a `HEAD` to branch off of.
///
/// Thin `()`-returning wrapper around `common::init_repo_with_main_commit`:
/// this file's callers never need the `Repository` handle back (they
/// reopen the repo via `run_init`/the `git` CLI), so the shared
/// fixture's return value is simply discarded here rather than kept as
/// a second, differently-shaped copy.
fn init_repo_with_main_commit(dir: &Path) {
    let _repo = common::init_repo_with_main_commit(dir);
}

/// Owns a tempdir with a single `umbod` shim script chmod 0755.
///
/// The shim forwards every argument to the Cargo-built `umbod` binary
/// path captured at compile time via `CARGO_BIN_EXE_umbod`, so that when
/// the pre-commit hook runs `exec umbod validate`, it lands in the
/// release-built test binary rather than searching the user's `PATH`.
struct UmbodShim {
    /// Tempdir holding the `bin/umbod` shim. Kept alive for the test's
    /// duration via field ownership.
    _dir: TempDir,
    /// Absolute path to the `bin/` directory containing the shim.
    bin_dir: PathBuf,
}

impl UmbodShim {
    /// Build a fresh shim tempdir.
    ///
    /// # Errors
    ///
    /// Panics on any I/O failure — only used in tests where panics are
    /// the appropriate failure mode.
    fn new() -> Self {
        let dir = tempdir().expect("tempdir for umbod shim");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("mkdir bin");
        // CARGO_BIN_EXE_<name> is set by Cargo when building integration
        // tests; this expands to the release-mode umbod binary path.
        let umbod_bin = env!("CARGO_BIN_EXE_umbod");
        let shim_path = bin_dir.join("umbod");
        // The shim re-execs the absolute test binary so a child `git`
        // invocation that puts `bin_dir` first in PATH still runs OUR
        // umbod, not whatever the developer has globally installed.
        let shim_body = format!("#!/usr/bin/env bash\nexec \"{umbod_bin}\" \"$@\"\n");
        fs::write(&shim_path, shim_body).expect("write umbod shim");
        // CAST: 0o755 is a fixed POSIX mode constant (rwxr-xr-x); not
        // arithmetic, no truncation.
        let mut perms = fs::metadata(&shim_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&shim_path, perms).unwrap();
        Self { _dir: dir, bin_dir }
    }

    /// Return a `PATH` value with `bin_dir` prepended to the existing
    /// host `PATH`. The hook's `umbod validate` lookup will hit our shim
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
fn run_git(cwd: &Path, shim: &UmbodShim, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("PATH", shim.path_with_shim())
        .env("GIT_AUTHOR_NAME", "umbod-test")
        .env("GIT_AUTHOR_EMAIL", "umbod-test@invalid.local")
        .env("GIT_COMMITTER_NAME", "umbod-test")
        .env("GIT_COMMITTER_EMAIL", "umbod-test@invalid.local")
        .output()
        .expect("spawn git")
}

/// Set up a repo, run `umbod init <slug>`, check out `topic/<slug>`, and
/// return the `(project_root_tempdir, project_root_path, shim)` triple
/// every test starts from.
///
/// Post-amendment-A1 `umbod init` no longer creates `.umbod/worktrees/`;
/// the runtime owns worktree creation. The `git commit` invocations
/// these tests drive run against the project root with `HEAD` on the
/// `topic/<slug>` branch (the runtime emulates this checkout step
/// before spawning a cycle agent). The pre-commit hook still lives at
/// `<project_root>/.git/hooks/pre-commit` regardless of the post-A1
/// layout — there is exactly one hook per project.
fn setup_initialised(slug: &str) -> (TempDir, PathBuf, UmbodShim) {
    let dir = tempdir().expect("tempdir for project");
    init_repo_with_main_commit(dir.path());
    run_init(slug, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("umbod init must succeed");
    let project_root = dir.path().to_path_buf();
    let shim = UmbodShim::new();

    // Author the INTENT brief ON `main` and commit it through the
    // hook before switching to `topic/<slug>`. Post Step 3 the hook
    // rejects INTENT edits from `topic/*`; tests that need a
    // non-empty INTENT body (every test on the happy path does, to
    // pass `check_intent_present`) must therefore land the brief on
    // `main` first — which is exactly the production protocol (the
    // PI authors INTENT on `main`, the LLM works on the topic
    // branch).
    let intent_rel = format!("__threads__/{slug}/INTENT.md");
    let intent_abs = project_root.join(&intent_rel);
    let mut body = fs::read_to_string(&intent_abs).unwrap();
    body.push_str("Real PI brief: ship the test.\n");
    fs::write(&intent_abs, body).unwrap();
    let add = run_git(&project_root, &shim, &["add", &intent_rel]);
    assert!(
        add.status.success(),
        "setup_initialised: main add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );
    let commit = run_git(
        &project_root,
        &shim,
        &["commit", "-m", "pi: author INTENT brief"],
    );
    assert!(
        commit.status.success(),
        "setup_initialised: main commit failed: {}",
        String::from_utf8_lossy(&commit.stderr)
    );

    // Re-point the `topic/<slug>` branch at main (it was created off
    // the scaffold commit, before the brief commit), then `git
    // checkout` it through the shell so the index/working tree are
    // both definitively reset to the new tree — using libgit2's
    // `set_head` + `checkout_head(force)` leaves the index out of
    // sync in our tempdirs in a way that occasionally surfaces stale
    // staged paths.
    let branch_name = format!("topic/{slug}");
    let force_branch = run_git(
        &project_root,
        &shim,
        &["branch", "-f", &branch_name, "main"],
    );
    assert!(
        force_branch.status.success(),
        "setup_initialised: branch -f failed: {}",
        String::from_utf8_lossy(&force_branch.stderr)
    );
    let checkout = run_git(
        &project_root,
        &shim,
        &["checkout", &branch_name],
    );
    assert!(
        checkout.status.success(),
        "setup_initialised: checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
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
        "missing umbod-managed sentinel: {body}"
    );
    assert!(
        body.contains("umbod validate"),
        "hook does not exec umbod validate: {body}"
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

    // INTENT.md was already authored on `main` by `setup_initialised`
    // and inherited onto the topic branch. The clean-commit shape we
    // exercise here is the LLM-legal one: append to INBOX.md (the
    // PI-write file the LLM only reads/acks, but `git add` of an LLM
    // edit there is not blocked by the hook — only INTENT is
    // PI-write-only at the hook level).
    let inbox = wt.join("__threads__").join("test-topic").join("INBOX.md");
    let mut body = fs::read_to_string(&inbox).unwrap_or_default();
    body.push_str("\nllm: clean-commit smoke marker\n");
    fs::write(&inbox, body).unwrap();

    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/INBOX.md"]);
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

    // Replace the `state: needs-pi-review` line (init's scaffold default)
    // with an invalid enum value. `parse_status` rejects anything outside
    // the closed taxonomy, so validate flags `status-frontmatter-schema`.
    let corrupted = original.replace("state: needs-pi-review", "state: bogus-not-a-real-state");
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
    // The hook surfaces umbod validate's stderr/stdout. The validation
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
    // We mutate INBOX.md (not INTENT — INTENT.md is now PI-write-only
    // at the hook level on `topic/*`).
    fs::write(&status_path, original).unwrap();
    let inbox = wt.join("__threads__").join("test-topic").join("INBOX.md");
    let mut inbox_body = fs::read_to_string(&inbox).unwrap_or_default();
    inbox_body.push_str("\nllm: smoke marker after STATUS restore\n");
    fs::write(&inbox, inbox_body).unwrap();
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
// so the old validate-time orphan-cycle invariant — "every on-disk cycle dir
// must have its tag" — fired on every legitimate mid-cycle commit and
// forced `--no-verify`. The check was relocated to `umbod wake` (one-line
// advisory) and `umbod begin-cycle` (refuse-on-orphan-without-resume);
// the hook itself no longer fights the legitimate working shape.
//
// The two tests below codify the inverted invariant: the hook MUST let
// a mid-cycle commit through, and an untagged `cycle-NNN/` directory on
// `topic/<slug>` MUST NOT cause the hook to reject the commit.
// ---------------------------------------------------------------------------

#[test]
fn orphan_cycle_dir_does_not_block_commit_on_topic() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // INTENT.md is already authored on `main` by `setup_initialised`
    // (the brief inherits onto the topic branch). The orphan-cycle
    // shape we exercise here is the legitimate mid-cycle working
    // state — an untagged `cycle-000/` directory the LLM staged
    // between `begin-cycle` and `finish-cycle`.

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

    // INTENT.md is already authored on `main` and inherited onto the
    // topic branch by `setup_initialised`. Nothing more to prep on the
    // brief itself.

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
        &["commit", "-m", "umbod: mid-cycle WORKLOG progress"],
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
/// at `refs/umbod/cycle-hashes/<slug>/<NNN>`) without driving
/// `umbod finish-cycle` end-to-end (which would entail a real signal
/// classification, INTENT snapshot, etc. — out of scope for hook tests).
fn seal_cycle(wt: &Path, shim: &UmbodShim, slug: &str, n: u32) {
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

    // INTENT.md is already authored on `main` by `setup_initialised`
    // and inherited onto the topic branch; we do not touch it here
    // (the hook would reject any staged INTENT mod on a topic
    // branch per Step 3).

    // Stage only the new cycle dir — explicitly NOT `__threads__/`
    // wholesale, because that could sweep in unrelated PI files if
    // the fixture ever leaves any dirty.
    let cycle_rel = format!("__threads__/{slug}/cycles/cycle-{n:03}");
    let add = run_git(wt, shim, &["add", &cycle_rel]);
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
    // Messaging rule: the fact names the sealing tag and prescribes no
    // git command.
    assert!(
        combined.contains("cycle/test-topic/000"),
        "diagnostic should name the tag that seals the cycle; got: {combined}"
    );
    assert!(
        !combined.contains("git restore"),
        "diagnostic must not prescribe a remedy; got: {combined}"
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

// ---------------------------------------------------------------------------
// Step 3: INTENT.md write protection on topic branches.
// INTENT.md is PI-write-only (`folder-spec.md` §2). The hook rejects
// any staged `__threads__/<slug>/INTENT.md` modification when HEAD is
// on `topic/*`; the same edit from `main` (the PI's normal working
// context) must pass through.
// ---------------------------------------------------------------------------

#[test]
fn staging_intent_modification_on_topic_branch_rejects() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // Author a real INTENT body. `umbod init` leaves INTENT.md as a
    // scaffold header; we add an LLM-driven append to simulate the
    // forbidden write.
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    body.push_str("LLM-side rewrite of the brief (forbidden).\n");
    fs::write(&intent, body).unwrap();

    let add = run_git(
        &wt,
        &shim,
        &["add", "__threads__/test-topic/INTENT.md"],
    );
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "test: INTENT edit on topic"],
    );
    assert!(
        !commit.status.success(),
        "INTENT edit on topic/<slug> must be rejected; \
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
        combined.contains("intent-write-on-topic"),
        "hook should surface `intent-write-on-topic`; got: {combined}"
    );
    assert!(
        combined.contains("PI-write-only"),
        "diagnostic should name the rule; got: {combined}"
    );
    // Messaging rule: state the fact (staged on a topic branch), name no
    // umbod command as a remedy.
    assert!(
        combined.contains("topic/test-topic"),
        "diagnostic should name the topic branch; got: {combined}"
    );
    assert!(
        !combined.contains("umbod ack") && !combined.contains("umbod ask"),
        "diagnostic must not prescribe a umbod command; got: {combined}"
    );
}

#[test]
fn staging_intent_modification_on_main_passes() {
    // Initialise the topic but stay on `main` (skip the topic-branch
    // checkout `setup_initialised` does last). The same INTENT edit
    // must pass — that is the PI's legitimate write path.
    let dir = tempdir().expect("tempdir for project");
    init_repo_with_main_commit(dir.path());
    run_init("test-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("umbod init must succeed");
    let wt = dir.path().to_path_buf();
    let shim = UmbodShim::new();

    // Confirm we're still on `main` (init must not stomp HEAD).
    let repo = Repository::open(&wt).expect("open repo for branch assert");
    let head = repo.head().expect("HEAD");
    assert_eq!(
        head.shorthand(),
        Some("main"),
        "test precondition: must remain on main"
    );
    drop(head);
    drop(repo);

    // Author a real INTENT body. On `main`, this is the PI's brief.
    let intent = wt.join("__threads__").join("test-topic").join("INTENT.md");
    let mut body = fs::read_to_string(&intent).unwrap();
    body.push_str("PI brief authored on main.\n");
    fs::write(&intent, body).unwrap();

    let add = run_git(
        &wt,
        &shim,
        &["add", "__threads__/test-topic/INTENT.md"],
    );
    assert!(
        add.status.success(),
        "git add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "pi: author brief on main"],
    );
    assert!(
        commit.status.success(),
        "INTENT edit on main must pass; stdout: {} stderr: {}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
}

#[test]
fn staging_other_topic_intent_from_topic_branch_rejects() {
    // Stand up two topics so the hook can be cornered: HEAD is on
    // `topic/test-topic`, but we stage an edit to `other-topic`'s
    // INTENT.md. The rule is asymmetric across topics — any
    // `__threads__/<*>/INTENT.md` mutation from a `topic/*` branch is
    // forbidden, not just the topic whose branch matches.
    let (_project_dir, wt, shim) = setup_initialised("test-topic");

    // Add a second topic. `umbod init` must run from `main`, so switch
    // back via shell git (deterministic index reset), init
    // `other-topic`, author its brief, commit, then return to the
    // topic branch.
    let checkout_main = run_git(&wt, &shim, &["checkout", "main"]);
    assert!(
        checkout_main.status.success(),
        "checkout main failed: {}",
        String::from_utf8_lossy(&checkout_main.stderr)
    );

    run_init("other-topic", &wt, OutputMode::Human, &ColorConfig::disabled()).expect("umbod init other-topic");

    let other_intent = wt
        .join("__threads__")
        .join("other-topic")
        .join("INTENT.md");
    let mut other_body = fs::read_to_string(&other_intent).unwrap();
    other_body.push_str("Real PI brief: ship the other test.\n");
    fs::write(&other_intent, other_body).unwrap();
    let add_main = run_git(
        &wt,
        &shim,
        &["add", "__threads__/other-topic/INTENT.md"],
    );
    assert!(
        add_main.status.success(),
        "main add failed: {}",
        String::from_utf8_lossy(&add_main.stderr)
    );
    let commit_main = run_git(
        &wt,
        &shim,
        &["commit", "-m", "pi: author other-topic brief on main"],
    );
    assert!(
        commit_main.status.success(),
        "main commit must pass; stderr: {}",
        String::from_utf8_lossy(&commit_main.stderr)
    );

    // Re-point `topic/test-topic` at main (so it sees the new brief
    // for `other-topic` as well) and switch back to it via shell git.
    let force_branch = run_git(
        &wt,
        &shim,
        &["branch", "-f", "topic/test-topic", "main"],
    );
    assert!(
        force_branch.status.success(),
        "branch -f failed: {}",
        String::from_utf8_lossy(&force_branch.stderr)
    );
    let checkout = run_git(&wt, &shim, &["checkout", "topic/test-topic"]);
    assert!(
        checkout.status.success(),
        "checkout topic failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );

    // Now mutate `other-topic`'s INTENT from `topic/test-topic`. This
    // is the forbidden cross-topic write.
    let mut body = fs::read_to_string(&other_intent).unwrap();
    body.push_str("Cross-topic rewrite from topic/test-topic.\n");
    fs::write(&other_intent, body).unwrap();
    let add = run_git(
        &wt,
        &shim,
        &["add", "__threads__/other-topic/INTENT.md"],
    );
    assert!(
        add.status.success(),
        "cross-topic add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let commit = run_git(
        &wt,
        &shim,
        &["commit", "-m", "test: cross-topic INTENT edit"],
    );
    assert!(
        !commit.status.success(),
        "cross-topic INTENT edit must be rejected; \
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
        combined.contains("intent-write-on-topic"),
        "hook should surface `intent-write-on-topic`; got: {combined}"
    );
    assert!(
        combined.contains("other-topic"),
        "diagnostic should mention the cross-topic slug; got: {combined}"
    );
}

// ---------------------------------------------------------------------------
// validate_detections: a clone without `refs/umbod/*` must not be blocked
// by the hook (advisory, not violation), while the two new fault shapes
// (topic/folder mismatch, leftover conflict markers) are.
// ---------------------------------------------------------------------------

#[test]
fn missing_hash_ref_does_not_block_commit() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");
    seal_cycle(&wt, &shim, "test-topic", 0);
    // A clone fetches tags but not `refs/umbod/*`: drop the hash ref.
    let repo = Repository::open(&wt).expect("open repo");
    repo.find_reference("refs/umbod/cycle-hashes/test-topic/000")
        .expect("seal_cycle stored the hash ref")
        .delete()
        .expect("delete hash ref");
    drop(repo);

    let inbox = wt.join("__threads__").join("test-topic").join("INBOX.md");
    let mut body = fs::read_to_string(&inbox).unwrap_or_default();
    body.push_str("\nllm: commit in a clone without refs/umbod\n");
    fs::write(&inbox, body).unwrap();
    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/INBOX.md"]);
    assert!(add.status.success());
    let commit = run_git(&wt, &shim, &["commit", "-m", "test: clone without hash refs"]);
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(
        commit.status.success(),
        "a missing hash ref must not block the commit; got: {combined}"
    );
    assert!(
        !combined.contains("cycle-dir-hash-drift"),
        "must not be reported as drift; got: {combined}"
    );
}

#[test]
fn conflict_markers_and_topic_mismatch_block_commit() {
    let (_project_dir, wt, shim) = setup_initialised("test-topic");
    let topic_dir = wt.join("__threads__").join("test-topic");

    let inbox = topic_dir.join("INBOX.md");
    let mut body = fs::read_to_string(&inbox).unwrap_or_default();
    body.push_str("<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> main\n");
    fs::write(&inbox, body).unwrap();
    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/INBOX.md"]);
    assert!(add.status.success());
    let commit = run_git(&wt, &shim, &["commit", "-m", "should fail: markers"]);
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(!commit.status.success(), "markers must block: {combined}");
    assert!(combined.contains("conflict-markers"), "{combined}");

    // Drop the marker edit from the index and the worktree, then
    // introduce the mismatch.
    let reset_inbox = run_git(&wt, &shim, &["checkout", "HEAD", "--", "__threads__/test-topic/INBOX.md"]);
    assert!(reset_inbox.status.success());
    let status = topic_dir.join("STATUS.md");
    let original = fs::read_to_string(&status).unwrap();
    let mismatched = original.replace("topic: test-topic", "topic: other-topic");
    assert_ne!(original, mismatched, "replacement must change content");
    fs::write(&status, mismatched).unwrap();
    let add = run_git(&wt, &shim, &["add", "__threads__/test-topic/STATUS.md"]);
    assert!(add.status.success());
    let commit = run_git(&wt, &shim, &["commit", "-m", "should fail: topic"]);
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&commit.stdout),
        String::from_utf8_lossy(&commit.stderr),
    );
    assert!(!commit.status.success(), "mismatch must block: {combined}");
    assert!(combined.contains("status-topic-mismatch"), "{combined}");
}
