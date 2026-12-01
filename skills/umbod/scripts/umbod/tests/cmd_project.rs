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

use tempfile::{tempdir, TempDir};

/// Create a fresh tempdir that looks like a real umbod project root —
/// i.e. it has a `__threads__/` subdirectory — so `ProjectRegistry::add`
/// / `::reassign`'s `topics::is_umbod_project` gate accepts it.
///
/// Every `--add`/`--reassign` happy-path test in this file needs a path
/// that passes both tiers of validation (exists as a directory, AND
/// looks like an umbod project); a bare `tempdir()` only satisfies the
/// first. Kept local to this file rather than added to `tests/common/`
/// per the leaf spec — it is specific to `umbod project`'s own
/// validation rules, not a general-purpose fixture.
fn umbod_project_dir() -> TempDir {
    let dir = tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("__threads__")).expect("mkdir __threads__");
    dir
}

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

/// Like [`run_umbod`], but also sets the child's working directory —
/// needed only by the relative-path absolutization test below, where
/// the resolved absolute path depends on `cwd` at the time `umbod`
/// absolutizes a relative `--add`/`--reassign` path argument.
fn run_umbod_with_cwd(cwd: &Path, config_dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(common::umbod_bin())
        .args(args)
        .current_dir(cwd)
        .env("UMBOD_CONFIG_DIR", config_dir)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (code, stdout, stderr)
}

// ---------------------------------------------------------------------------
// Step 3 — CRUD, --confirm preview/apply, name validation, JSON
// ---------------------------------------------------------------------------

#[test]
fn add_dry_run_previews_without_writing() {
    let config_dir = tempdir().unwrap();
    let project_path = umbod_project_dir();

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
    let project_path = umbod_project_dir();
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
    let alpha_path = umbod_project_dir();
    let beta_path = umbod_project_dir();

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
    let project_path = umbod_project_dir();
    let moved_path = umbod_project_dir();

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
    let project_path = umbod_project_dir();
    let other_path = umbod_project_dir();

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
    let project_path = umbod_project_dir();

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
    let project_path = umbod_project_dir();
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
    // The fixture has no topics, so the rolled-up state is `null`, but the
    // key is always present.
    assert!(
        entries[0].get("state").is_some_and(serde_json::Value::is_null),
        "entries[0] must carry a null `state`: {}",
        entries[0]
    );

    // A hand-edited relative entry (`add` always absolutizes) keeps its
    // REGISTERED path in `--json`, not the config-dir-resolved one.
    let toml = config_dir.path().join("projects.toml");
    let mut registry = std::fs::read_to_string(&toml).expect("add wrote projects.toml");
    registry.push_str("\n[projects.rel]\npath = \"rel/proj\"\n");
    std::fs::write(&toml, registry).unwrap();
    let (code, stdout, stderr) = run_umbod(config_dir.path(), &["--json", "project"]);
    assert_eq!(code, 0, "json list must succeed; stderr={stderr}");
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("json list parses");
    let rel = parsed["entries"]
        .as_array()
        .expect("entries must be an array")
        .iter()
        .find(|e| e["name"] == "rel")
        .unwrap_or_else(|| panic!("`rel` entry missing: {stdout}"));
    assert_eq!(rel["path"], "rel/proj", "path must be the registered path as stored");
}

#[test]
fn preview_and_applied_add_differ_only_in_verb_tense() {
    let config_dir = tempdir().unwrap();
    let project_path = umbod_project_dir();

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

// ---------------------------------------------------------------------------
// Blocker fix — dry-run must agree with --confirm on precondition failure
// ---------------------------------------------------------------------------
//
// Each test below drives the SAME failing mutation twice against a fresh
// registry in the same starting state: once without `--confirm` (preview)
// and once with it (apply). Before the fix, the preview leg built its
// `ProjectView` straight from the CLI args without checking the registry,
// so it reported success (exit 0, "would ...") for an op that `--confirm`
// would then reject. The fix makes the preview run the identical
// `ProjectRegistry` method (against a scratch clone) that apply uses, so
// the two legs must now fail with byte-identical stderr and the same exit
// code.

#[test]
fn dry_run_duplicate_add_fails_identically_to_confirmed() {
    let config_dir = tempdir().unwrap();
    let first_path = umbod_project_dir();
    let other_path = umbod_project_dir();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", first_path.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "first add must succeed; stderr={stderr}");

    let (dry_code, _out, dry_stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", other_path.path().to_str().unwrap()],
    );
    let (confirm_code, _out, confirm_stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", other_path.path().to_str().unwrap(), "--confirm"],
    );

    assert_ne!(
        dry_code, 0,
        "dry-run duplicate add must be rejected, not preview happily; stderr={dry_stderr}"
    );
    assert_eq!(
        dry_code, confirm_code,
        "dry-run and --confirm must exit identically for the same failing add"
    );
    assert_eq!(
        dry_stderr, confirm_stderr,
        "dry-run and --confirm must report the identical error for the same failing add"
    );
    assert!(dry_stderr.contains("already exists"), "unexpected error: {dry_stderr}");
}

#[test]
fn dry_run_rename_onto_existing_name_fails_identically_to_confirmed() {
    let config_dir = tempdir().unwrap();
    let alpha_path = umbod_project_dir();
    let beta_path = umbod_project_dir();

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

    let (dry_code, _out, dry_stderr) =
        run_umbod(config_dir.path(), &["project", "alpha", "--rename", "beta"]);
    let (confirm_code, _out, confirm_stderr) = run_umbod(
        config_dir.path(),
        &["project", "alpha", "--rename", "beta", "--confirm"],
    );

    assert_ne!(
        dry_code, 0,
        "dry-run rename onto an existing name must be rejected; stderr={dry_stderr}"
    );
    assert_eq!(
        dry_code, confirm_code,
        "dry-run and --confirm must exit identically for the same failing rename"
    );
    assert_eq!(
        dry_stderr, confirm_stderr,
        "dry-run and --confirm must report the identical error for the same failing rename"
    );
    assert!(dry_stderr.contains("already exists"), "unexpected error: {dry_stderr}");
}

#[test]
fn dry_run_remove_of_missing_name_fails_identically_to_confirmed() {
    let config_dir = tempdir().unwrap();

    let (dry_code, _out, dry_stderr) =
        run_umbod(config_dir.path(), &["project", "ghost", "--remove"]);
    let (confirm_code, _out, confirm_stderr) =
        run_umbod(config_dir.path(), &["project", "ghost", "--remove", "--confirm"]);

    assert_ne!(
        dry_code, 0,
        "dry-run remove of a missing name must be rejected; stderr={dry_stderr}"
    );
    assert_eq!(
        dry_code, confirm_code,
        "dry-run and --confirm must exit identically for the same missing-name remove"
    );
    assert_eq!(
        dry_stderr, confirm_stderr,
        "dry-run and --confirm must report the identical error for the same missing-name remove"
    );
    assert!(dry_stderr.contains("no project named"), "unexpected error: {dry_stderr}");
}

#[test]
fn dry_run_rename_of_missing_old_name_fails_identically_to_confirmed() {
    let config_dir = tempdir().unwrap();

    let (dry_code, _out, dry_stderr) =
        run_umbod(config_dir.path(), &["project", "ghost", "--rename", "whatever"]);
    let (confirm_code, _out, confirm_stderr) = run_umbod(
        config_dir.path(),
        &["project", "ghost", "--rename", "whatever", "--confirm"],
    );

    assert_ne!(
        dry_code, 0,
        "dry-run rename of a missing old name must be rejected; stderr={dry_stderr}"
    );
    assert_eq!(
        dry_code, confirm_code,
        "dry-run and --confirm must exit identically for the same missing-name rename"
    );
    assert_eq!(
        dry_stderr, confirm_stderr,
        "dry-run and --confirm must report the identical error for the same missing-name rename"
    );
    assert!(dry_stderr.contains("no project named"), "unexpected error: {dry_stderr}");
}

#[test]
fn dry_run_reassign_of_missing_name_fails_identically_to_confirmed() {
    let config_dir = tempdir().unwrap();
    let new_path = tempdir().unwrap();

    let (dry_code, _out, dry_stderr) = run_umbod(
        config_dir.path(),
        &["project", "ghost", "--reassign", new_path.path().to_str().unwrap()],
    );
    let (confirm_code, _out, confirm_stderr) = run_umbod(
        config_dir.path(),
        &["project", "ghost", "--reassign", new_path.path().to_str().unwrap(), "--confirm"],
    );

    assert_ne!(
        dry_code, 0,
        "dry-run reassign of a missing name must be rejected; stderr={dry_stderr}"
    );
    assert_eq!(
        dry_code, confirm_code,
        "dry-run and --confirm must exit identically for the same missing-name reassign"
    );
    assert_eq!(
        dry_stderr, confirm_stderr,
        "dry-run and --confirm must report the identical error for the same missing-name reassign"
    );
    assert!(dry_stderr.contains("no project named"), "unexpected error: {dry_stderr}");
}

// ---------------------------------------------------------------------------
// Should-fix #1 — preview must show the absolutized path, not the raw arg
// ---------------------------------------------------------------------------

#[test]
fn preview_of_relative_path_shows_absolutized_path_matching_confirmed() {
    let config_dir = tempdir().unwrap();
    let workdir = tempdir().unwrap();
    let relative = "sub/proj";
    // `require_existing_dir` + `is_umbod_project` must both pass on the
    // *resolved* (absolutized) path, so the relative target itself needs
    // to exist as a real umbod project rooted at `workdir`.
    std::fs::create_dir_all(workdir.path().join(relative).join("__threads__"))
        .expect("mkdir sub/proj/__threads__");

    let (code, dry_stdout, stderr) = run_umbod_with_cwd(
        workdir.path(),
        config_dir.path(),
        &["project", "relproj", "--add", relative],
    );
    assert_eq!(code, 0, "dry-run add with relative path must succeed; stderr={stderr}");
    assert!(
        !dry_stdout.contains("`sub/proj`"),
        "preview must show the absolutized path, not the raw relative arg verbatim; got: {dry_stdout}"
    );

    let (code, applied_stdout, stderr) = run_umbod_with_cwd(
        workdir.path(),
        config_dir.path(),
        &["project", "relproj", "--add", relative, "--confirm"],
    );
    assert_eq!(code, 0, "confirmed add with relative path must succeed; stderr={stderr}");

    // Same normalization as `preview_and_applied_add_differ_only_in_verb_tense`:
    // once the verb/severity words are stripped, the remaining text --
    // including the absolutized path -- must be byte-identical between the
    // preview and the applied run. If the preview had echoed the raw
    // relative arg instead of the absolutized path, this would fail.
    let normalized_dry = dry_stdout.replace("would add", "<VERB>").replace("warn:", "<SEV>:");
    let normalized_applied = applied_stdout.replace("added", "<VERB>").replace("ok:", "<SEV>:");
    assert_eq!(
        normalized_dry, normalized_applied,
        "preview (relative path) and applied output must differ only in verb tense, \
         with an identical absolutized path in both:\ndry-run: {dry_stdout:?}\napplied: {applied_stdout:?}"
    );
}

// ---------------------------------------------------------------------------
// Path-validation rejection — `--add`/`--reassign` must not silently
// accept a nonexistent or non-umbod-project path.
// ---------------------------------------------------------------------------

#[test]
fn add_rejects_path_that_does_not_exist() {
    let config_dir = tempdir().unwrap();
    let parent = tempdir().unwrap();
    let missing = parent.path().join("does-not-exist-here");

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", missing.to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 4, "nonexistent path must be rejected with exit 4 (E_NOTFOUND); stderr={stderr}");
    assert!(
        stderr.contains("E_NOTFOUND"),
        "nonexistent path must map to E_NOTFOUND; got: {stderr}"
    );
    assert!(
        !registry_path(config_dir.path()).exists(),
        "a rejected path must never reach the registry file"
    );
}

#[test]
fn reassign_rejects_path_that_does_not_exist() {
    let config_dir = tempdir().unwrap();
    let project_path = umbod_project_dir();
    let parent = tempdir().unwrap();
    let missing = parent.path().join("does-not-exist-here");

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", project_path.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "add must succeed; stderr={stderr}");

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--reassign", missing.to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 4, "nonexistent path must be rejected with exit 4 (E_NOTFOUND); stderr={stderr}");
    assert!(
        stderr.contains("E_NOTFOUND"),
        "nonexistent path must map to E_NOTFOUND; got: {stderr}"
    );
}

#[test]
fn add_rejects_real_directory_that_is_not_an_umbod_project() {
    let config_dir = tempdir().unwrap();
    // A real, existing directory -- but with no `__threads__/` inside.
    let bare_dir = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", bare_dir.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(
        code, 8,
        "a real directory lacking __threads__/ must be rejected with exit 8 (E_ARGUMENT); stderr={stderr}"
    );
    assert!(
        stderr.contains("E_ARGUMENT"),
        "not-an-umbod-project path must map to E_ARGUMENT; got: {stderr}"
    );
    assert!(
        !registry_path(config_dir.path()).exists(),
        "a rejected path must never reach the registry file"
    );
}

#[test]
fn reassign_rejects_real_directory_that_is_not_an_umbod_project() {
    let config_dir = tempdir().unwrap();
    let project_path = umbod_project_dir();
    let bare_dir = tempdir().unwrap();

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--add", project_path.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "add must succeed; stderr={stderr}");

    let (code, _out, stderr) = run_umbod(
        config_dir.path(),
        &["project", "foo", "--reassign", bare_dir.path().to_str().unwrap(), "--confirm"],
    );
    assert_eq!(
        code, 8,
        "a real directory lacking __threads__/ must be rejected with exit 8 (E_ARGUMENT); stderr={stderr}"
    );
    assert!(
        stderr.contains("E_ARGUMENT"),
        "not-an-umbod-project path must map to E_ARGUMENT; got: {stderr}"
    );
}
