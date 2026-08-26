//! Integration tests for the Project API's `root_resolution` leaf —
//! the `--project` / `--directory` global flags and the
//! `main::resolve_project_root` precedence they drive.
//!
//! Every test here spawns the compiled `umbod` binary as a subprocess
//! (mirrors `tests/cmd_questions.rs`'s `cmd_questions_cli_status_flag_...`
//! idiom) rather than calling library entry points directly, because
//! the behaviour under test — how `dispatch` resolves a project root
//! from process-level argv/cwd/env before ever reaching a command
//! handler — only exists at the process boundary. Registry-touching
//! tests set `UMBOD_CONFIG_DIR` via `Command::env` on the CHILD
//! process only, never `std::env::set_var` on the test process itself,
//! so parallel tests in this file (and the rest of the suite) can
//! never race on that global or touch the real `~/.config/umbod`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::tempdir;

/// Run `umbod <args...>` with `cwd` as the process's current working
/// directory. `config_dir`, when given, is exported to the CHILD
/// process only as `UMBOD_CONFIG_DIR` — the tests that pass it seed a
/// `projects.toml` under that same directory first.
fn run_umbod(args: &[&str], cwd: &Path, config_dir: Option<&Path>) -> Output {
    let mut cmd = Command::new(common::umbod_bin());
    cmd.args(args).current_dir(cwd);
    if let Some(dir) = config_dir {
        cmd.env("UMBOD_CONFIG_DIR", dir);
    }
    cmd.output().expect("failed to spawn umbod binary")
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Write a minimal `projects.toml` registering `name` -> `path` under
/// `config_dir`, matching the on-disk shape `config::ProjectRegistry`
/// round-trips (`[projects.<name>]` + `path = "..."`). Written by hand
/// rather than through `umbod project add` because that subcommand is
/// still a stub (see `src/commands/project.rs`) that does not touch
/// the registry yet.
fn seed_registry(config_dir: &Path, entries: &[(&str, &Path)]) {
    let mut toml = String::new();
    for (name, path) in entries {
        toml.push_str(&format!(
            "[projects.{name}]\npath = {:?}\n",
            path.display().to_string()
        ));
    }
    fs::write(config_dir.join("projects.toml"), toml).expect("write projects.toml");
}

/// Assert a topic's four scaffold files exist under
/// `<project_root>/__threads__/<slug>/`.
fn assert_topic_scaffolded(project_root: &Path, slug: &str) {
    let topic_root = project_root.join("__threads__").join(slug);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        assert!(
            topic_root.join(name).is_file(),
            "missing `{name}` under {}",
            topic_root.display()
        );
    }
}

// ---------------------------------------------------------------------------
// Default: no --project / --directory
// ---------------------------------------------------------------------------

#[test]
fn no_flags_roots_at_cwd_and_existing_commands_behave_identically() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let project = tempdir().unwrap();
    common::init_repo_with_main_commit(project.path());

    // `umbod init` with no `--project`/`--directory` must still root at
    // the process cwd — byte-identical to pre-Project-API behaviour.
    let init_out = run_umbod(&["init", "my-topic"], project.path(), None);
    assert!(
        init_out.status.success(),
        "umbod init failed: {}",
        stderr_of(&init_out)
    );
    assert_topic_scaffolded(project.path(), "my-topic");

    // A read command (`show`) run from the same cwd must find the
    // topic it just scaffolded.
    let show_out = run_umbod(&["show", "my-topic"], project.path(), None);
    assert!(
        show_out.status.success(),
        "umbod show failed: {}",
        stderr_of(&show_out)
    );
    let stdout = String::from_utf8_lossy(&show_out.stdout);
    assert!(
        stdout.contains("my-topic"),
        "show output must name the topic: {stdout}"
    );
}

// ---------------------------------------------------------------------------
// --directory
// ---------------------------------------------------------------------------

#[test]
fn directory_flag_roots_at_the_named_sandbox_not_cwd() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    // `decoy` is the process cwd; `target` is what `--directory` names.
    // Only `target` is a git repo — if resolution ever fell back to
    // cwd, `umbod init` would fail to open a repository at `decoy` and
    // the test would catch that as a non-zero exit too.
    let decoy = tempdir().unwrap();
    let target = tempdir().unwrap();
    common::init_repo_with_main_commit(target.path());

    let target_str = target.path().to_str().unwrap();
    let init_out = run_umbod(
        &["--directory", target_str, "init", "my-topic"],
        decoy.path(),
        None,
    );
    assert!(
        init_out.status.success(),
        "umbod --directory init failed: {}",
        stderr_of(&init_out)
    );

    assert_topic_scaffolded(target.path(), "my-topic");
    assert!(
        !decoy.path().join("__threads__").exists(),
        "--directory must not touch the process cwd"
    );
}

#[test]
fn relative_directory_flag_is_joined_onto_cwd_end_to_end() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    // `parent` is the process cwd; `target` (a plain relative
    // subdirectory name) is what `--directory` names, so this exercises
    // the relative-path branch of `resolve_project_root` through the
    // real CLI, not just the `main.rs` unit tests.
    let parent = tempdir().unwrap();
    let target = parent.path().join("target-project");
    fs::create_dir_all(&target).unwrap();
    common::init_repo_with_main_commit(&target);

    let init_out = run_umbod(
        &["--directory", "target-project", "init", "my-topic"],
        parent.path(),
        None,
    );
    assert!(
        init_out.status.success(),
        "umbod --directory (relative) init failed: {}",
        stderr_of(&init_out)
    );
    assert_topic_scaffolded(&target, "my-topic");
}

// ---------------------------------------------------------------------------
// --project
// ---------------------------------------------------------------------------

#[test]
fn project_flag_roots_there_and_overrides_a_simultaneous_directory_flag() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let config_dir = tempdir().unwrap();
    let registered_root = tempdir().unwrap();
    let decoy_directory = tempdir().unwrap();
    common::init_repo_with_main_commit(registered_root.path());
    // `decoy_directory` is deliberately NOT a git repo: if `--project`
    // failed to win, `umbod init` would fail to open a repository
    // there and this test would catch that as a non-zero exit.
    seed_registry(config_dir.path(), &[("alpha", registered_root.path())]);

    let decoy_str = decoy_directory.path().to_str().unwrap();
    let init_out = run_umbod(
        &["--project", "alpha", "--directory", decoy_str, "init", "my-topic"],
        // cwd is arbitrary (a third, unrelated tempdir) to prove
        // neither cwd nor --directory is what wins here.
        std::env::temp_dir().as_path(),
        Some(config_dir.path()),
    );
    assert!(
        init_out.status.success(),
        "umbod --project (overriding --directory) init failed: {}",
        stderr_of(&init_out)
    );

    assert_topic_scaffolded(registered_root.path(), "my-topic");
    assert!(
        !decoy_directory.path().join("__threads__").exists(),
        "--project must win over a simultaneously-passed --directory"
    );
}

// ---------------------------------------------------------------------------
// Project / Discover must skip root resolution entirely
// ---------------------------------------------------------------------------

#[test]
fn project_and_discover_arms_never_run_root_resolution() {
    // `project` and `discover` act on the cross-project registry
    // itself, not a project root, and must never trigger
    // `resolve_project_root` — not even to fail. Pairing each
    // subcommand with a deliberately UNREGISTERED `--project` name
    // proves resolution is genuinely skipped rather than merely
    // "happening not to fail here": if `dispatch` still called
    // `resolve_project_root` unconditionally before the match (the
    // regression this test guards), either invocation would fail with
    // `E_NOTFOUND` ("no project named ...") before the handler ever ran,
    // since `nonexistent` is not registered in the (empty) isolated
    // registry. `UMBOD_CONFIG_DIR` is pointed at a throwaway tempdir so
    // the `project ... --add --confirm` side effect writes there and can
    // never touch the real `~/.config/umbod/projects.toml` on the host.
    let cwd = tempdir().unwrap();
    let config_dir = tempdir().unwrap();
    // `--add` now requires an existing, real umbod project directory
    // (a `__threads__/` subdirectory) — a fictional `/tmp/some-path`
    // would fail that validation and confound this test's own
    // assertion that `project` never surfaces an `E_NOTFOUND` from
    // root resolution, since a path-validation `E_NOTFOUND` would look
    // identical here.
    let add_target = tempdir().unwrap();
    fs::create_dir_all(add_target.path().join("__threads__")).unwrap();

    let project_out = run_umbod(
        &[
            "--project",
            "nonexistent",
            "project",
            "some-name",
            "--add",
            add_target.path().to_str().unwrap(),
            "--confirm",
        ],
        cwd.path(),
        Some(config_dir.path()),
    );
    assert!(
        project_out.status.success(),
        "umbod --project nonexistent project ... must reach the (stub) `project` handler \
         instead of failing root resolution: {}",
        stderr_of(&project_out)
    );
    let project_stderr = stderr_of(&project_out);
    assert!(
        !project_stderr.contains("E_NOTFOUND") && !project_stderr.contains("no project named"),
        "`project` must never surface a registry-resolution error: {project_stderr}"
    );

    let discover_out = run_umbod(
        &["--project", "nonexistent", "discover", "/tmp"],
        cwd.path(),
        Some(config_dir.path()),
    );
    assert!(
        discover_out.status.success(),
        "umbod --project nonexistent discover ... must reach the (stub) `discover` handler \
         instead of failing root resolution: {}",
        stderr_of(&discover_out)
    );
    let discover_stderr = stderr_of(&discover_out);
    assert!(
        !discover_stderr.contains("E_NOTFOUND")
            && !discover_stderr.contains("no project named")
            && !discover_stderr.contains("failed to read current working directory"),
        "`discover` must never surface a root-resolution error: {discover_stderr}"
    );
}

// ---------------------------------------------------------------------------
// --project must absolutize a relative registered path
// ---------------------------------------------------------------------------

#[test]
fn project_flag_absolutizes_a_relative_registered_path_regardless_of_cwd() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    // The registry stores a RELATIVE path (as a hand-edited
    // `projects.toml` could) for a project actually located under
    // `config_dir` itself — the one anchor `resolve_project_root` uses
    // for a relative `--project` entry (see its doc comment: anchoring
    // on the invoking cwd instead would make a relative entry resolve
    // to a *different* root every time the caller happens to be
    // somewhere else, defeating `--project`'s location-independence
    // rather than preserving it). `--project` must resolve to the same
    // absolute location no matter which of two different, unrelated
    // directories the caller happens to be sitting in when they invoke
    // it.
    let config_dir = tempdir().unwrap();
    let relative = "some/relative/path/to/project";
    let full_target = config_dir.path().join(relative);
    fs::create_dir_all(&full_target).unwrap();
    common::init_repo_with_main_commit(&full_target);
    seed_registry(config_dir.path(), &[("alpha", Path::new(relative))]);

    // First cwd.
    let cwd_a = tempdir().unwrap();
    let out_a = run_umbod(
        &["--project", "alpha", "init", "topic-from-a"],
        cwd_a.path(),
        Some(config_dir.path()),
    );
    // Second, unrelated cwd.
    let cwd_b = tempdir().unwrap();
    let out_b = run_umbod(
        &["--project", "alpha", "init", "topic-from-b"],
        cwd_b.path(),
        Some(config_dir.path()),
    );

    assert!(
        out_a.status.success(),
        "umbod --project alpha (cwd A) init failed: {}",
        stderr_of(&out_a)
    );
    assert!(
        out_b.status.success(),
        "umbod --project alpha (cwd B) init failed: {}",
        stderr_of(&out_b)
    );

    // Both invocations must have resolved to the SAME absolute
    // location: `full_target` (joined onto `config_dir`, not onto
    // either `cwd_a`/`cwd_b`), regardless of which cwd invoked them.
    assert_topic_scaffolded(&full_target, "topic-from-a");
    assert_topic_scaffolded(&full_target, "topic-from-b");
}

// ---------------------------------------------------------------------------
// Resolved root must exist (fail-fast existence check)
// ---------------------------------------------------------------------------

#[test]
fn nonexistent_directory_fails_fast_with_exit_4() {
    // `resolve_project_root` now requires the resolved root to exist as
    // a directory (paths::require_existing_dir), for EVERY command —
    // this is the existence check, distinct from the separate
    // `__threads__/`-required check tested elsewhere. An ordinary
    // command (`status`) run against a `--directory` that names a path
    // which was never created must fail with `E_NOTFOUND` / exit 4,
    // not silently proceed or fail later with some other error.
    let cwd = tempdir().unwrap();
    let missing = cwd.path().join("does-not-exist-anywhere");

    let out = run_umbod(
        &["--directory", missing.to_str().unwrap(), "status"],
        cwd.path(),
        None,
    );
    assert!(
        !out.status.success(),
        "status against a nonexistent --directory must fail"
    );
    assert_eq!(
        out.status.code(),
        Some(4),
        "must exit 4 (E_NOTFOUND) for a nonexistent --directory; stderr: {}",
        stderr_of(&out)
    );
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("E_NOTFOUND"),
        "stderr must surface E_NOTFOUND; got: {stderr}"
    );
}

// ---------------------------------------------------------------------------
// __threads__/-required gate at dispatch, carved out for
// init/doctor/project/discover
// ---------------------------------------------------------------------------

#[test]
fn init_and_doctor_still_run_against_a_fresh_threads_less_directory() {
    // `init` and `doctor` are the two commands explicitly carved out of
    // the new `__threads__/`-required dispatch gate (in addition to
    // `project`/`discover`, which never resolve a root at all — see
    // `project_and_discover_arms_never_run_root_resolution`). Neither
    // must be blocked by a resolved root that has no `__threads__/` yet
    // — `init` is the very command that creates it, and `doctor`'s
    // contract never depended on it.
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let fresh = tempdir().unwrap();
    common::init_repo_with_main_commit(fresh.path());
    assert!(
        !fresh.path().join("__threads__").exists(),
        "fixture must start without __threads__/"
    );

    let doctor_out = run_umbod(&["doctor"], fresh.path(), None);
    assert!(
        doctor_out.status.success(),
        "umbod doctor must still succeed against a __threads__-less root: {}",
        stderr_of(&doctor_out)
    );

    let init_out = run_umbod(&["init", "my-topic"], fresh.path(), None);
    assert!(
        init_out.status.success(),
        "umbod init must still succeed against a __threads__-less root: {}",
        stderr_of(&init_out)
    );
    assert_topic_scaffolded(fresh.path(), "my-topic");
}

#[test]
fn ordinary_command_rejects_existing_threads_less_directory_with_exit_8() {
    // Distinct from `nonexistent_directory_fails_fast_with_exit_4`
    // above: this directory DOES exist (satisfies the existence check
    // added in Step 1), but has no `__threads__/`, so it must fail the
    // second, separate gate — with a different exit code (8, not 4).
    let existing = tempdir().unwrap();
    assert!(existing.path().is_dir());

    let out = run_umbod(
        &["--directory", existing.path().to_str().unwrap(), "status"],
        existing.path(),
        None,
    );
    assert!(
        !out.status.success(),
        "status against an existing-but-__threads__-less --directory must fail"
    );
    assert_eq!(
        out.status.code(),
        Some(8),
        "must exit 8 (E_ARGUMENT), distinct from Step 1's exit 4; stderr: {}",
        stderr_of(&out)
    );
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("E_ARGUMENT"),
        "stderr must surface E_ARGUMENT; got: {stderr}"
    );
    assert!(
        stderr.contains("__threads__"),
        "stderr must mention __threads__/ so the caller knows why; got: {stderr}"
    );
}

#[test]
fn project_flag_to_a_threads_less_registered_path_is_also_rejected_with_exit_8() {
    let config_dir = tempdir().unwrap();
    let registered_root = tempdir().unwrap();
    assert!(registered_root.path().is_dir());
    seed_registry(config_dir.path(), &[("alpha", registered_root.path())]);

    let out = run_umbod(
        &["--project", "alpha", "status"],
        std::env::temp_dir().as_path(),
        Some(config_dir.path()),
    );
    assert!(
        !out.status.success(),
        "status against a registered --project path with no __threads__/ must fail"
    );
    assert_eq!(
        out.status.code(),
        Some(8),
        "must exit 8 (E_ARGUMENT); stderr: {}",
        stderr_of(&out)
    );
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("E_ARGUMENT"),
        "stderr must surface E_ARGUMENT; got: {stderr}"
    );
}

#[test]
fn unknown_project_name_fails_listing_known_names() {
    let config_dir = tempdir().unwrap();
    let alpha_path = PathBuf::from("/nonexistent/alpha");
    let beta_path = PathBuf::from("/nonexistent/beta");
    seed_registry(
        config_dir.path(),
        &[("alpha", &alpha_path), ("beta", &beta_path)],
    );

    let out = run_umbod(
        &["--project", "does-not-exist", "status"],
        std::env::temp_dir().as_path(),
        Some(config_dir.path()),
    );
    assert!(
        !out.status.success(),
        "unknown --project must fail (non-zero exit)"
    );
    let stderr = stderr_of(&out);
    assert!(
        stderr.contains("alpha") && stderr.contains("beta") && stderr.contains("does-not-exist"),
        "error must name the unknown project and list every known one; got: {stderr}"
    );
}
