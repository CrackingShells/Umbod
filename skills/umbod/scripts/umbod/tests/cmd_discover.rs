//! Integration tests for `umbod discover` — spawns the real binary
//! against a fixture directory tree and a scoped registry config dir.
//!
//! Every spawn sets `UMBOD_CONFIG_DIR` on the CHILD process only (via
//! `Command::env`, never `std::env::set_var` on this test process) so
//! parallel `cargo test` runs never contend over a shared registry
//! file — each test gets its own private `projects.toml` location.
//!
//! ## Fixture tree
//!
//! ```text
//! <workspace>/
//!   proj-alpha/__threads__/          -- valid project, non-recursive hit
//!   plain-dir/                       -- no __threads__, excluded
//!   collide/__threads__/             -- valid project, but name collides
//!                                        with a pre-seeded registry entry
//!   nested/proj-beta/__threads__/    -- valid project, recursive-only hit
//! ```
//!
//! The registry config dir is pre-seeded with a `projects.toml` naming
//! `collide` at an unrelated path, written directly (not via `umbod
//! project --add`, which is still a stub leaf on this integration
//! branch as of this test's authoring).

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::tempdir;

/// Spawn `umbod <args>` with `UMBOD_CONFIG_DIR` set to `config_dir` on
/// the child process only, and capture `(exit_code, stdout, stderr)`.
fn run_umbod(config_dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(common::umbod_bin())
        .args(args)
        .env("UMBOD_CONFIG_DIR", config_dir)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (code, stdout, stderr)
}

/// Build the fixture tree described in the module doc under a fresh
/// tempdir; returns its root path.
fn build_fixture_tree() -> tempfile::TempDir {
    let workspace = tempdir().expect("workspace tempdir");
    let root = workspace.path();

    fs::create_dir_all(root.join("proj-alpha/__threads__")).expect("mkdir proj-alpha");
    fs::create_dir_all(root.join("plain-dir")).expect("mkdir plain-dir");
    fs::create_dir_all(root.join("collide/__threads__")).expect("mkdir collide");
    fs::create_dir_all(root.join("nested/proj-beta/__threads__")).expect("mkdir nested/proj-beta");

    workspace
}

/// Build a config dir pre-seeded with a `projects.toml` that registers
/// `collide` at an unrelated path (never inside the fixture tree, so it
/// never itself becomes a scan hit).
fn build_seeded_config_dir() -> tempfile::TempDir {
    let config_dir = tempdir().expect("config dir tempdir");
    let toml = "[projects.collide]\npath = \"/elsewhere/not-in-fixture\"\n";
    fs::write(config_dir.path().join("projects.toml"), toml).expect("seed projects.toml");
    config_dir
}

fn registry_bytes(config_dir: &Path) -> Vec<u8> {
    fs::read(config_dir.join("projects.toml")).expect("read projects.toml")
}

// ---------------------------------------------------------------------------
// Non-recursive vs --recursive candidate sets
// ---------------------------------------------------------------------------

#[test]
fn non_recursive_finds_only_top_level_project_not_nested() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "discover should exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let names: Vec<&str> = parsed["candidates"]
        .as_array()
        .expect("candidates array")
        .iter()
        .map(|c| c["name"].as_str().expect("name"))
        .collect();

    assert!(names.contains(&"proj-alpha"), "must find top-level proj-alpha: {names:?}");
    assert!(
        !names.contains(&"proj-beta"),
        "non-recursive must NOT find nested proj-beta: {names:?}"
    );
}

#[test]
fn recursive_finds_nested_project() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "--json",
            "discover",
            workspace.path().to_str().unwrap(),
            "--recursive",
        ],
    );
    assert_eq!(code, 0, "discover --recursive should exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let names: Vec<&str> = parsed["candidates"]
        .as_array()
        .expect("candidates array")
        .iter()
        .map(|c| c["name"].as_str().expect("name"))
        .collect();

    assert!(names.contains(&"proj-alpha"), "recursive must still find proj-alpha: {names:?}");
    assert!(names.contains(&"proj-beta"), "recursive must find nested proj-beta: {names:?}");
}

// ---------------------------------------------------------------------------
// Plain dir excluded; collision skipped with a warning
// ---------------------------------------------------------------------------

#[test]
fn plain_directory_without_threads_dir_is_excluded() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "discover should exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let names: Vec<&str> = parsed["candidates"]
        .as_array()
        .expect("candidates array")
        .iter()
        .map(|c| c["name"].as_str().expect("name"))
        .collect();

    assert!(
        !names.contains(&"plain-dir"),
        "plain-dir (no __threads__) must never be a candidate: {names:?}"
    );
}

#[test]
fn name_collision_with_registry_is_skipped_with_warning() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "discover should exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let candidates = parsed["candidates"].as_array().expect("candidates array");
    let collide = candidates
        .iter()
        .find(|c| c["name"].as_str() == Some("collide"))
        .expect("`collide` must still appear as a candidate (found on disk), just skipped");

    assert_eq!(
        collide["action"]["kind"].as_str(),
        Some("skip_collision"),
        "collide must be skipped for a name collision: {collide:?}"
    );
    assert!(
        collide["action"]["reason"]
            .as_str()
            .expect("reason string")
            .contains("already registered"),
        "skip reason must explain the collision: {collide:?}"
    );

    // Human-format render must carry the warning text too (never a glyph).
    let (code_h, stdout_h, stderr_h) = run_umbod(
        config_dir.path(),
        &["discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code_h, 0, "human discover should exit 0; stderr={stderr_h}");
    assert!(
        stdout_h.contains("skip:") && stdout_h.contains("already registered"),
        "human output must surface the skip reason: {stdout_h}"
    );
    for glyph in ["\u{2713}", "\u{2717}", "\u{26a0}", "\u{23f8}", "\u{1f512}"] {
        assert!(
            !stdout_h.contains(glyph),
            "human output must not contain retired glyph {glyph:?}: {stdout_h}"
        );
    }
}

// ---------------------------------------------------------------------------
// --confirm gates actual registration; dry run never touches the file
// ---------------------------------------------------------------------------

#[test]
fn dry_run_leaves_registry_file_unchanged() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();
    let before = registry_bytes(config_dir.path());

    let (code, _stdout, stderr) = run_umbod(
        config_dir.path(),
        &["discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "dry-run discover should exit 0; stderr={stderr}");

    let after = registry_bytes(config_dir.path());
    assert_eq!(before, after, "dry run (no --confirm) must not touch projects.toml");
}

#[test]
fn confirm_registers_non_collision_candidates_only() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "--json",
            "discover",
            workspace.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "discover --confirm should exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(parsed["dry_run"].as_bool(), Some(false), "--confirm must set dry_run=false");

    let saved = fs::read_to_string(config_dir.path().join("projects.toml")).expect("read projects.toml");

    assert!(
        saved.contains("proj-alpha"),
        "proj-alpha must be registered after --confirm: {saved:?}"
    );
    // `collide`'s ORIGINAL seeded path must survive untouched — the
    // scan-discovered `collide/__threads__` dir must never overwrite it.
    assert!(
        saved.contains("/elsewhere/not-in-fixture"),
        "pre-existing `collide` registration must be left untouched: {saved:?}"
    );
    // proj-beta is nested and this run was non-recursive, so it must
    // never appear in the registry either.
    assert!(
        !saved.contains("proj-beta"),
        "non-recursive --confirm must not register the nested proj-beta: {saved:?}"
    );
}

#[test]
fn confirm_with_recursive_registers_nested_project_too() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();

    let (code, _stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "discover",
            workspace.path().to_str().unwrap(),
            "--recursive",
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "discover --recursive --confirm should exit 0; stderr={stderr}");

    let saved = fs::read_to_string(config_dir.path().join("projects.toml")).expect("read projects.toml");
    assert!(saved.contains("proj-alpha"), "proj-alpha must be registered: {saved:?}");
    assert!(saved.contains("proj-beta"), "recursive --confirm must register nested proj-beta: {saved:?}");
}

/// Regression guard: running `--confirm` twice in a row must not error
/// on the second run — the first run's registrations turn the
/// previously-Add candidates into (harmless) same-name collisions with
/// themselves, not a crash.
#[test]
fn confirm_is_idempotent_on_a_second_run() {
    let workspace = build_fixture_tree();
    let config_dir = build_seeded_config_dir();
    let path = workspace.path().to_str().unwrap();

    let (code1, _out1, err1) = run_umbod(config_dir.path(), &["discover", path, "--confirm"]);
    assert_eq!(code1, 0, "first --confirm run should exit 0; stderr={err1}");

    let (code2, _out2, err2) = run_umbod(config_dir.path(), &["discover", path, "--confirm"]);
    assert_eq!(code2, 0, "second --confirm run should also exit 0 (idempotent); stderr={err2}");
}

// ---------------------------------------------------------------------------
// BLOCKER regression: an invalid-slug basename must not abort the batch
// ---------------------------------------------------------------------------

/// Fixture mixing a directory whose basename fails `validate_slug`
/// (`MyInvalidName` — uppercase letters are not in the slug alphabet)
/// with two ordinary valid directories, all under one root.
fn build_invalid_name_fixture() -> tempfile::TempDir {
    let workspace = tempdir().expect("workspace tempdir");
    let root = workspace.path();

    fs::create_dir_all(root.join("MyInvalidName/__threads__")).expect("mkdir invalid-name project");
    fs::create_dir_all(root.join("valid-one/__threads__")).expect("mkdir valid-one");
    fs::create_dir_all(root.join("valid-two/__threads__")).expect("mkdir valid-two");

    workspace
}

#[test]
fn dry_run_shows_invalid_basename_as_skip_not_add() {
    let workspace = build_invalid_name_fixture();
    let config_dir = tempdir().expect("config dir");

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "dry-run discover must still exit 0; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON — the view must render");
    let candidates = parsed["candidates"].as_array().expect("candidates array");

    let invalid = candidates
        .iter()
        .find(|c| c["name"].as_str() == Some("MyInvalidName"))
        .expect("MyInvalidName must still appear as a candidate, just skipped");
    assert_eq!(
        invalid["action"]["kind"].as_str(),
        Some("skip_invalid_name"),
        "invalid basename must be skip_invalid_name, not add: {invalid:?}"
    );

    for valid_name in ["valid-one", "valid-two"] {
        let valid = candidates
            .iter()
            .find(|c| c["name"].as_str() == Some(valid_name))
            .unwrap_or_else(|| panic!("{valid_name} must be discovered: {candidates:?}"));
        assert_eq!(
            valid["action"]["kind"].as_str(),
            Some("add"),
            "{valid_name} must still be queued to add: {valid:?}"
        );
    }
}

/// The blocker itself: under `--confirm`, an invalid-basename sibling
/// must not abort the whole batch — every valid, non-colliding
/// candidate in the same scan must still be registered, exit 0, and
/// the view must still render (not a bare `E_INTERNAL`).
#[test]
fn confirm_registers_valid_siblings_despite_invalid_basename_present() {
    let workspace = build_invalid_name_fixture();
    let config_dir = tempdir().expect("config dir");

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "--json",
            "discover",
            workspace.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(
        code, 0,
        "an invalid basename among the candidates must not abort --confirm; stderr={stderr}"
    );

    // The view must have rendered (not a bare error) — parseable JSON
    // with the full candidate set, action kinds included.
    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON — the view must have rendered");
    assert_eq!(parsed["dry_run"].as_bool(), Some(false));

    let saved = fs::read_to_string(config_dir.path().join("projects.toml")).expect("read projects.toml");
    assert!(saved.contains("valid-one"), "valid-one must be registered: {saved:?}");
    assert!(saved.contains("valid-two"), "valid-two must be registered: {saved:?}");
    assert!(
        !saved.contains("MyInvalidName"),
        "the invalid basename must never reach the registry: {saved:?}"
    );
}

// ---------------------------------------------------------------------------
// SHOULD-FIX #5: a bad path is a clear error; an empty dir is not
// ---------------------------------------------------------------------------

#[test]
fn nonexistent_path_is_a_clear_nonzero_error() {
    let config_dir = tempdir().expect("config dir");
    let missing = "/definitely/does/not/exist/on/this/machine";

    let (code, _stdout, stderr) = run_umbod(config_dir.path(), &["discover", missing]);
    assert_ne!(code, 0, "a nonexistent path must not silently exit 0");
    assert!(
        stderr.contains("does not exist") || stderr.contains("not a directory"),
        "stderr must explain the bad path: {stderr}"
    );
}

#[test]
fn file_path_is_a_clear_nonzero_error() {
    let config_dir = tempdir().expect("config dir");
    let workspace = tempdir().expect("workspace");
    let file_path = workspace.path().join("just-a-file.txt");
    fs::write(&file_path, b"not a directory").expect("write file");

    let (code, _stdout, stderr) = run_umbod(config_dir.path(), &["discover", file_path.to_str().unwrap()]);
    assert_ne!(code, 0, "a file path (not a directory) must not silently exit 0");
    assert!(
        stderr.contains("not a directory"),
        "stderr must explain the path is not a directory: {stderr}"
    );
}

#[test]
fn empty_directory_is_not_an_error_and_yields_zero_candidates() {
    let config_dir = tempdir().expect("config dir");
    let empty_workspace = tempdir().expect("empty workspace");

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", empty_workspace.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "an empty but real directory must exit 0, not error; stderr={stderr}");

    let parsed: Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(
        parsed["candidates"].as_array().map(Vec::len),
        Some(0),
        "empty dir must yield zero candidates: {parsed:?}"
    );
}

/// The progress line is drawn only on an interactive stderr in human
/// mode. `Command::output()` always pipes the child's stderr — never a
/// TTY — so this is the same "piped stderr" shape a redirected-to-file
/// invocation would see: zero progress bytes, full stop.
#[test]
fn discover_recursive_writes_nothing_to_non_tty_stderr() {
    let config_dir = tempdir().expect("config dir");
    let workspace = build_fixture_tree();

    let (code, _stdout, stderr) =
        run_umbod(config_dir.path(), &["discover", workspace.path().to_str().unwrap(), "--recursive"]);

    assert_eq!(code, 0, "a clean recursive scan must exit 0");
    assert!(stderr.is_empty(), "piped (non-TTY) stderr must carry zero progress-line bytes: {stderr:?}");
}

/// `--jobs` is bounded above: clap accepts any `u16`, and an unbounded
/// value made `ignore` try to spawn that many OS threads and panic with
/// exit 101 once the per-user process limit was hit. Both ends of the
/// range must fail with the documented `E_ARGUMENT` (8), not a panic.
#[test]
fn discover_jobs_out_of_range_is_invalid_argument() {
    let config_dir = tempdir().expect("config dir");
    let workspace = build_fixture_tree();
    let root = workspace.path().to_str().unwrap();

    for bad in ["0", "65", "65535"] {
        let (code, _stdout, stderr) = run_umbod(config_dir.path(), &["discover", root, "--recursive", "-j", bad]);
        assert_eq!(code, 8, "-j {bad} must exit E_ARGUMENT (8), not panic: {stderr}");
    }
    let (code, _stdout, stderr) = run_umbod(config_dir.path(), &["discover", root, "--recursive", "-j", "64"]);
    assert_eq!(code, 0, "-j 64 is the inclusive upper bound: {stderr}");
}

/// `--json` output is unaffected by the progress line's existence: it
/// never touches stdout, and `--json` never draws it in the first
/// place (human mode only) — stdout must still parse cleanly.
#[test]
fn discover_recursive_json_stdout_parses() {
    let config_dir = tempdir().expect("config dir");
    let workspace = build_fixture_tree();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["--json", "discover", workspace.path().to_str().unwrap(), "--recursive"],
    );

    assert_eq!(code, 0, "a clean recursive --json scan must exit 0; stderr={stderr}");
    assert!(stderr.is_empty(), "--json must never draw a progress line: {stderr:?}");
    let parsed: Value = serde_json::from_str(&stdout).expect("--json stdout must parse as JSON");
    assert!(parsed["candidates"].as_array().is_some(), "parsed JSON must carry a candidates array: {parsed:?}");
}
