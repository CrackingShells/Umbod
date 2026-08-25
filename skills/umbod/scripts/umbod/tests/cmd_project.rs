//! Integration tests for `umbod project` — CRUD against the
//! cross-project registry, `--confirm` preview/apply parity, name
//! validation UX, and JSON round-tripping.
//!
//! Every test spawns the compiled binary (via `common::umbod_bin`) and
//! sets `UMBOD_CONFIG_DIR` on the *child process's* environment (never
//! `std::env::set_var` on this test binary's own process) so:
//!
//! - each test gets its own scratch `projects.toml` location, isolated
//!   from every other test's registry;
//! - `cargo test`'s default parallel test execution cannot race on a
//!   shared mutable env var (unlike `config.rs`'s own unit tests, which
//!   hold an `ENV_GUARD` mutex specifically because they mutate their
//!   own process's env in-place);
//! - the real `~/.config/umbod/projects.toml` on the machine running
//!   the suite is never read or written.
//!
//! `umbod project` has no branch-alignment gate and does not touch
//! git at all, so every test runs from a plain [`tempfile::tempdir`]
//! with no `git init`.

mod common;

use std::path::Path;
use std::process::Command;

use tempfile::tempdir;

/// Spawn `umbod <args>` with `UMBOD_CONFIG_DIR` set to `config_dir` on
/// the child's environment, and no other environment inheritance
/// changes. Returns `(exit_code, stdout, stderr)`.
fn run_umbod(config_dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(common::umbod_bin())
        .args(args)
        .env("UMBOD_CONFIG_DIR", config_dir)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    // CAST: `code()` returns `Option<i32>`; default to -1 when killed
    // by signal so the caller can still assert non-success.
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (code, stdout, stderr)
}

/// Path to the registry file under `config_dir`, mirroring
/// `config.rs`'s private `REGISTRY_FILE_NAME` constant (not exposed
/// publicly, so duplicated here as a literal — the on-disk file name
/// is part of the documented layout in the module docs, not an
/// internal implementation detail).
fn registry_path(config_dir: &Path) -> std::path::PathBuf {
    config_dir.join("projects.toml")
}

// ---------------------------------------------------------------------------
// Step 3 — CRUD, --confirm preview/apply, name validation, JSON
// ---------------------------------------------------------------------------

#[test]
fn add_dry_run_previews_without_writing() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", project_path.path().to_str().unwrap()],
    );

    assert_eq!(code, 0, "dry-run add must succeed; stderr={stderr}");
    assert!(
        stdout.contains("would add"),
        "dry-run add must say 'would add'; got: {stdout}"
    );
    assert!(
        !registry_path(config_dir.path()).exists(),
        "dry-run add must not create projects.toml"
    );
}

#[test]
fn add_confirm_persists_and_show_reflects_it() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();
    let project_path_str = project_path.path().to_str().unwrap();

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            project_path_str,
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "confirmed add must succeed; stderr={stderr}");
    assert!(
        stdout.contains("added"),
        "confirmed add must say 'added'; got: {stdout}"
    );
    assert!(
        registry_path(config_dir.path()).exists(),
        "confirmed add must create projects.toml"
    );

    let (code, stdout, stderr) = run_umbod(config_dir.path(), &["project", "foo"]);
    assert_eq!(code, 0, "show must succeed after add; stderr={stderr}");
    assert!(
        stdout.contains("foo"),
        "show output must mention the project name; got: {stdout}"
    );
    assert!(
        stdout.contains(project_path_str),
        "show output must mention the registered path; got: {stdout}"
    );
}

#[test]
fn list_with_no_name_enumerates_every_registered_project() {
    let config_dir = tempdir().unwrap();
    let alpha_path = tempdir().unwrap();
    let beta_path = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "alpha", "--add", alpha_path.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "add alpha must succeed; stderr={stderr}");
    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "beta", "--add", beta_path.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "add beta must succeed; stderr={stderr}");

    let (code, stdout, stderr) = run_umbod(config_dir.path(), &["project"]);
    assert_eq!(code, 0, "list must succeed; stderr={stderr}");
    assert!(stdout.contains("alpha"), "list must mention alpha; got: {stdout}");
    assert!(stdout.contains("beta"), "list must mention beta; got: {stdout}");
}

#[test]
fn rename_reassign_remove_round_trip() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();
    let moved_path = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            project_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "add must succeed; stderr={stderr}");

    // --rename
    let (code, stdout, stderr) =
        run_umbod(config_dir.path(), &["project", "foo", "--rename", "bar", "--confirm"]);
    assert_eq!(code, 0, "rename must succeed; stderr={stderr}");
    assert!(stdout.contains("renamed"), "rename output: {stdout}");
    let (code, stdout, stderr) = run_umbod(config_dir.path(), &["project", "bar"]);
    assert_eq!(code, 0, "show renamed name must succeed; stderr={stderr}");
    assert!(stdout.contains("bar"), "show output: {stdout}");
    let (code, _out, _err) = run_umbod(config_dir.path(), &["project", "foo"]);
    assert_ne!(code, 0, "old name must no longer resolve after rename");

    // --reassign
    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "bar",
            "--reassign",
            moved_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "reassign must succeed; stderr={stderr}");
    assert!(stdout.contains("reassigned"), "reassign output: {stdout}");
    let (code, stdout, stderr) = run_umbod(config_dir.path(), &["project", "bar"]);
    assert_eq!(code, 0, "show after reassign must succeed; stderr={stderr}");
    assert!(
        stdout.contains(moved_path.path().to_str().unwrap()),
        "show after reassign must reflect the new path; got: {stdout}"
    );

    // --remove
    let (code, stdout, stderr) =
        run_umbod(config_dir.path(), &["project", "bar", "--remove", "--confirm"]);
    assert_eq!(code, 0, "remove must succeed; stderr={stderr}");
    assert!(stdout.contains("removed"), "remove output: {stdout}");
    let (code, _out, _err) = run_umbod(config_dir.path(), &["project", "bar"]);
    assert_ne!(code, 0, "removed name must no longer resolve");
}

#[test]
fn duplicate_add_is_rejected() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();
    let other_path = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            project_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "first add must succeed; stderr={stderr}");

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            other_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_ne!(code, 0, "duplicate add must be rejected");
    assert!(
        stderr.contains("already exists"),
        "duplicate add error must mention 'already exists'; got: {stderr}"
    );
}

#[test]
fn mutation_on_missing_name_is_rejected() {
    let config_dir = tempdir().unwrap();

    let (code, _out, stderr) =
        run_umbod(config_dir.path(), &["project", "ghost", "--remove", "--confirm"]);
    assert_ne!(code, 0, "removing an unknown name must be rejected");
    assert!(
        stderr.contains("no project named"),
        "missing-name error must be clear; got: {stderr}"
    );
}

/// The routed `config_registry` review finding: `validate_slug`'s
/// shared error message says "invalid topic slug", which is wrong
/// wording for a project name. `umbod project` must surface
/// project-flavoured wording ("invalid project name") instead, and
/// exit with `E_ARGUMENT` (exit code 8) rather than falling through to
/// a generic internal error.
#[test]
fn invalid_project_name_reports_project_wording_not_topic_slug() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "Not-A-Slug",
            "--add",
            project_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_ne!(code, 0, "invalid project name must be rejected");
    assert!(
        stderr.contains("invalid project name"),
        "error must use project-flavoured wording; got: {stderr}"
    );
    assert!(
        !stderr.contains("invalid topic slug"),
        "error must NOT leak the topic-flavoured wording; got: {stderr}"
    );
    assert!(
        stderr.contains("E_ARGUMENT"),
        "invalid name must map to E_ARGUMENT, not a generic internal error; got: {stderr}"
    );
    assert!(
        !registry_path(config_dir.path()).exists(),
        "a rejected name must never reach the registry file"
    );
}

#[test]
fn json_mode_round_trips_the_view() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();
    let project_path_str = project_path.path().to_str().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            project_path_str,
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "add must succeed; stderr={stderr}");

    let (code, stdout, stderr) =
        run_umbod(config_dir.path(), &["--json", "project", "foo"]);
    assert_eq!(code, 0, "json show must succeed; stderr={stderr}");

    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("json show output must parse as JSON");
    assert_eq!(parsed["op"], "show");
    assert_eq!(parsed["name"], "foo");
    let entries = parsed["entries"].as_array().expect("entries must be an array");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["name"], "foo");
    assert_eq!(entries[0]["path"], project_path_str);
}

#[test]
fn preview_and_applied_add_differ_only_in_verb_tense() {
    let config_dir = tempdir().unwrap();
    let project_path = tempdir().unwrap();

    let (code, dry_stdout, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", project_path.path().to_str().unwrap()],
    );
    assert_eq!(code, 0, "dry-run add must succeed; stderr={stderr}");

    let (code, applied_stdout, stderr) = run_umbod(
        config_dir.path(),
        &[
            "project",
            "foo",
            "--add",
            project_path.path().to_str().unwrap(),
            "--confirm",
        ],
    );
    assert_eq!(code, 0, "confirmed add must succeed; stderr={stderr}");

    // Swap the tense-specific fragments so the remaining text should
    // be byte-identical: structure (name, path, arrow, KeyValues
    // labels) never changes between preview and applied — only the
    // verb AND its paired severity word do (`to_document` branches on
    // `dry_run` for verb/severity together, never for structure).
    let normalized_dry = dry_stdout.replace("would add", "<VERB>").replace("warn:", "<SEV>:");
    let normalized_applied = applied_stdout.replace("added", "<VERB>").replace("ok:", "<SEV>:");
    assert_eq!(
        normalized_dry, normalized_applied,
        "preview and applied output must differ only in verb tense:\n\
         dry-run: {dry_stdout:?}\napplied: {applied_stdout:?}"
    );
}
