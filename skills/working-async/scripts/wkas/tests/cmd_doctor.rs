//! Integration tests for `wkas doctor` — four-state staleness coverage
//! and provenance embedding.
//!
//! ## Test placement rationale
//!
//! The staleness logic (`OK` / `STALE` / `WARN-dirty` / `UNKNOWN-missing`)
//! depends on `BUILD_GIT_SHA`, `BUILD_GIT_DIRTY`, and `BUILD_SOURCE_DIR`,
//! which are compile-time constants embedded by `build.rs`.  A test binary
//! has fixed embedded values, so exercising the four states by spawning the
//! compiled binary and manipulating git repos would require the test binary
//! to have been built from a specific SHA in a specific temp directory — not
//! reproducible.
//!
//! Instead we use the `assess_staleness` seam added to
//! [`wkas::commands::doctor`] in A-4.  The seam is a pure inner function that
//! accepts `built_sha`, `built_dirty`, and `source_dir` as parameters;
//! `check_staleness` (the runtime path) calls it with the `env!`-embedded
//! constants, so runtime behaviour is unchanged.  Tests call the seam with
//! controlled inputs via a `tempfile` git repo.
//!
//! The `version_carries_sha` test uses the spawned binary (via
//! `CARGO_BIN_EXE_wkas`) for what the binary CAN show deterministically
//! without manipulating build constants.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;
use wkas::commands::doctor::{assess_staleness, Staleness};

// ---------------------------------------------------------------------------
// Git repo fixture helpers
// ---------------------------------------------------------------------------

/// Initialise a bare-minimum git repo at `dir` with one commit and
/// return the full 40-char HEAD SHA.
///
/// Configures a local `user.name` / `user.email` so the commit does not
/// rely on the test runner's global git identity.
fn init_git_repo_with_commit(dir: &Path) -> String {
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git must be on PATH");
        assert!(status.success(), "git {:?} failed", args);
    };

    git(&["init", "-b", "main"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@test.local"]);

    let readme = dir.join("README.md");
    fs::write(&readme, "init\n").expect("write README");

    git(&["add", "README.md"]);
    git(&["commit", "-m", "init"]);

    head_sha(dir)
}

/// Return the full 40-char HEAD SHA for the git repo at `dir`.
fn head_sha(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["-C", dir.to_str().unwrap(), "rev-parse", "HEAD"])
        .output()
        .expect("git rev-parse HEAD");
    assert!(out.status.success(), "git rev-parse HEAD failed");
    String::from_utf8(out.stdout)
        .expect("utf8")
        .trim()
        .to_owned()
}

/// Return the path to the `wkas` binary under test.
fn wkas_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_wkas"))
}

// ---------------------------------------------------------------------------
// Step 1 — OK, WARN-dirty, UNKNOWN states, and provenance
// ---------------------------------------------------------------------------

/// `OK` state: `built_sha` matches the source repo HEAD, tree was clean.
///
/// `assess_staleness` must return `Staleness::Ok` and a message containing
/// "up to date".
#[test]
fn doctor_ok() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipping doctor_ok: git CLI not on PATH");
        return;
    }

    let dir = tempdir().unwrap();
    let full_sha = init_git_repo_with_commit(dir.path());
    // Use the 7-char short form as the embedded "built sha".
    let short_sha = &full_sha[..7];

    let (staleness, message) =
        assess_staleness(short_sha, "false", dir.path().to_str().unwrap());

    assert_eq!(
        staleness,
        Staleness::Ok,
        "built sha == source HEAD, clean tree => staleness must be Ok; message: {message}"
    );
    assert!(
        message.contains("up to date"),
        "OK message must say 'up to date'; got: {message}"
    );
}

/// `WARN-dirty` state: SHA matches but `built_dirty == "true"`.
///
/// `assess_staleness` must return `Staleness::Warn` with a message
/// containing "dirty".
#[test]
fn doctor_warn_dirty() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipping doctor_warn_dirty: git CLI not on PATH");
        return;
    }

    let dir = tempdir().unwrap();
    let full_sha = init_git_repo_with_commit(dir.path());
    let short_sha = &full_sha[..7];

    // Simulate a binary built from a dirty tree (SHA still matches HEAD).
    let (staleness, message) =
        assess_staleness(short_sha, "true", dir.path().to_str().unwrap());

    assert_eq!(
        staleness,
        Staleness::Warn,
        "SHA match + dirty flag => staleness must be Warn; message: {message}"
    );
    assert!(
        message.contains("dirty"),
        "WARN message must contain 'dirty'; got: {message}"
    );
}

/// `UNKNOWN` state: `source_dir` does not exist (not a git repo, or absent).
///
/// `assess_staleness` must return `Staleness::Unknown` with a message
/// containing "source not at".
#[test]
fn doctor_unknown_missing_source() {
    // No real git repo needed — we pass a path that does not exist.
    let absent = "/tmp/__wkas_test_absent_source_dir_that_does_not_exist__";

    let (staleness, message) = assess_staleness("abc1234", "false", absent);

    assert_eq!(
        staleness,
        Staleness::Unknown,
        "absent source dir => staleness must be Unknown; message: {message}"
    );
    assert!(
        message.contains("source not at"),
        "UNKNOWN message must contain 'source not at'; got: {message}"
    );
}

/// Provenance: `wkas --version` output carries a 7+ character hex SHA.
///
/// Uses the spawned binary so the check covers the actual embedded constant
/// produced by `build.rs`, not a test fixture.
#[test]
fn version_carries_sha() {
    let output = Command::new(wkas_bin())
        .arg("--version")
        .output()
        .expect("spawn wkas --version");

    assert!(output.status.success(), "wkas --version must exit 0");

    let stdout = String::from_utf8(output.stdout).expect("utf8");

    // The version string embeds `(sha timestamp...)` per build.rs.  Verify
    // at least 7 consecutive hex chars appear, covering the SHA field.
    let has_sha = stdout.split_whitespace().any(|tok| {
        // Strip surrounding punctuation: `(`, `)`, trailing `,`.
        let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        clean.len() >= 7 && clean.chars().all(|c| c.is_ascii_hexdigit())
    });

    assert!(
        has_sha,
        "wkas --version must embed a 7+ char hex SHA; got: {stdout:?}"
    );
}
