//! Integration tests for the error formatter and mutating-command
//! summaries (Step 3 of `cmd_ux_polish`).
//!
//! Two halves:
//!
//! - **Error taxonomy**: pure unit tests against
//!   [`umbod::ux::error::UmbodError`]. Each variant must surface its
//!   stable code and exit code; `code()` and `exit_code()` together
//!   form the public contract scripts branch on.
//!
//! - **Mutating-command summaries**: per-command spawn tests that
//!   exercise the release binary inside a temp git repo, assert that
//!   the success path prints a one-line summary on stdout, and assert
//!   the error path prints `umbod: error[...]: ...` on stderr with the
//!   correct exit code.
//!
//! The summary tests build the umbod binary via `cargo test --release`
//! (the harness handles the build). The error-taxonomy tests touch
//! only the library surface and run without spawning anything.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::ux::error::UmbodError;

// ---------------------------------------------------------------------------
// 1. Error taxonomy — pure unit tests
// ---------------------------------------------------------------------------

#[test]
fn umbod_error_codes_are_stable() {
    let cases = [
        (UmbodError::SchemaInvalid("x".into()), "E_SCHEMA", 2),
        (UmbodError::Conflict("x".into()), "E_CONFLICT", 3),
        (UmbodError::NotFound("x".into()), "E_NOTFOUND", 4),
        (UmbodError::ConcurrentEdit("x".into()), "E_CONCURRENT", 5),
        (UmbodError::IoError("x".into()), "E_IO", 6),
        (UmbodError::Refused("x".into()), "E_REFUSED", 7),
        (UmbodError::ValidationFailed("x".into()), "E_VALIDATION", 1),
        (UmbodError::InvalidArgument("x".into()), "E_ARGUMENT", 8),
        (UmbodError::Internal("x".into()), "E_INTERNAL", 15),
    ];
    for (err, expected_code, expected_exit) in &cases {
        assert_eq!(err.code(), *expected_code, "code drift on {err:?}");
        assert_eq!(
            err.exit_code(),
            *expected_exit,
            "exit code drift on {err:?}",
        );
        assert!(
            (1..=15).contains(&err.exit_code()),
            "exit code must be in 1..=15 for {err:?}",
        );
    }
}

#[test]
fn umbod_error_display_carries_inner_message() {
    let e = UmbodError::Refused("topic locked by other writer".into());
    let s = format!("{e}");
    assert!(
        s.contains("topic locked by other writer"),
        "Display must surface the inner detail: {s}"
    );
}

// ---------------------------------------------------------------------------
// 2. Mutating-command summaries — spawn tests
// ---------------------------------------------------------------------------

fn umbod_bin() -> PathBuf {
    // `CARGO_BIN_EXE_umbod` is injected by Cargo for integration tests and points
    // at the freshly-built binary for the current profile, so `cargo test` is
    // self-contained and never runs a stale `target/release/umbod`.
    PathBuf::from(env!("CARGO_BIN_EXE_umbod"))
}

fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// Initialise a fresh repo at `dir` with one `main` commit, mirroring
/// the helper in the lifecycle integration tests.
fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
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

/// Spawn `umbod <args>` from `cwd` and capture (exit_code, stdout, stderr).
fn run_umbod(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(umbod_bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build --release` first");
    // CAST: `code()` returns `Option<i32>`; default to -1 when killed
    // by signal so the caller can still assert non-success.
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (code, stdout, stderr)
}

#[test]
fn ux_summary_init_prints_one_line_with_gutter_glyph() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    let (code, stdout, stderr) = run_umbod(dir.path(), &["init", "demo"]);
    assert_eq!(code, 0, "init should exit 0; stderr={stderr}");
    let line = stdout.lines().last().expect("at least one line");
    assert!(
        line.contains('\u{258F}'),
        "summary must contain the ▏ gutter glyph: {line:?}"
    );
    assert!(
        line.contains("init") || line.contains("topic demo"),
        "summary must mention the verb / topic: {line:?}"
    );
}

#[test]
fn ux_summary_init_json_prints_envelope() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    let (code, stdout, _stderr) = run_umbod(dir.path(), &["--json", "init", "demo"]);
    assert_eq!(code, 0, "init --json should exit 0");
    let line = stdout.lines().last().expect("at least one line");
    let v: Value = serde_json::from_str(line).expect("summary line must be JSON");
    assert_eq!(v["ok"], true);
    assert_eq!(v["command"], "init");
    assert_eq!(v["topic"], "demo");
    assert!(v["details"]["branch"].is_string());
    // Post-amendment-A1: `umbod init` no longer creates a worktree, so
    // the success envelope's `details` carries `intent_path` (the
    // canonical path to the freshly-scaffolded INTENT.md) and
    // `main_commit` (the scaffold commit's OID) instead of the
    // pre-A1 `worktree` field.
    assert!(v["details"]["intent_path"].is_string());
    assert!(v["details"]["main_commit"].is_string());
}

#[test]
fn ux_summary_pause_prints_state_change() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let (code, _stdout, stderr) = run_umbod(dir.path(), &["init", "demo"]);
    assert_eq!(code, 0, "init failed: {stderr}");

    // `umbod init` now scaffolds `needs-pi-review`; force `active` on
    // disk (this test drives the release binary directly, not the
    // library API) since the assertion below specifically checks the
    // `active` → `paused` wording.
    let status_path = dir.path().join("__threads__").join("demo").join("STATUS.md");
    let status_body = fs::read_to_string(&status_path).unwrap();
    fs::write(&status_path, status_body.replace("state: needs-pi-review", "state: active")).unwrap();

    // Post `pi_branch_alignment`: PI lifecycle commands enforce
    // HEAD-on-`main`. `umbod init` already leaves HEAD on `main`, so
    // `umbod pause` runs against the canonical PI files and commits
    // the state-change on `main` (no per-topic worktree directory).
    let (code, stdout, stderr) = run_umbod(dir.path(), &["pause", "demo"]);
    assert_eq!(code, 0, "pause should exit 0; stderr={stderr}");
    let line = stdout.lines().last().expect("at least one line");
    assert!(line.contains('\u{258F}'), "summary must include ▏ gutter glyph: {line:?}");
    assert!(
        line.contains("active") && line.contains("paused"),
        "summary should encode the state transition: {line:?}",
    );
}

#[test]
fn ux_error_format_uses_stable_envelope_for_unknown_topic() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    // No topic exists — `umbod pause` should fail.
    let (code, _stdout, stderr) = run_umbod(dir.path(), &["pause", "ghost"]);
    assert_ne!(code, 0, "pause on unknown topic must exit non-zero");
    // Canon form: `▏ error[E_…]: message` — the `error[E_…]` substring
    // is always present and greppable regardless of colour mode.
    assert!(
        stderr.contains("error[E_"),
        "stderr must contain the greppable error[E_…] substring: {stderr:?}"
    );
    // Gutter glyph must be present in human mode.
    assert!(
        stderr.contains('\u{258F}'),
        "stderr must contain the ▏ gutter glyph: {stderr:?}"
    );
    // No retired glyphs.
    for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
        assert!(!stderr.contains(g), "retired glyph `{g}` must not appear: {stderr:?}");
    }
    // When spawned via `Command`, stderr is piped — not a TTY — so no
    // ANSI escape bytes should appear.
    assert!(
        !stderr.contains('\x1b'),
        "piped stderr must contain no ANSI escape bytes: {stderr:?}"
    );
}

#[test]
fn ux_error_format_no_color_flag_suppresses_escapes() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let (code, _stdout, stderr) = run_umbod(dir.path(), &["--no-color", "pause", "ghost"]);
    assert_ne!(code, 0, "pause on unknown topic must exit non-zero");
    assert!(
        stderr.contains("error[E_"),
        "stderr must contain error[E_…] with --no-color: {stderr:?}"
    );
    assert!(
        !stderr.contains('\x1b'),
        "--no-color must suppress all ANSI escape bytes: {stderr:?}"
    );
}

#[test]
fn ux_error_format_uses_json_envelope_under_json_flag() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let (code, _stdout, stderr) = run_umbod(dir.path(), &["--json", "pause", "ghost"]);
    assert_ne!(code, 0, "pause on unknown topic must exit non-zero");
    let line = stderr.lines().last().expect("at least one stderr line");
    let v: Value = serde_json::from_str(line).expect("stderr line must be JSON");
    assert_eq!(v["ok"], false);
    assert!(v["code"].is_string());
    assert!(v["error"].is_string());
}
