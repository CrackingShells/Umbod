//! Integration tests for `umbod doctor` — four-state staleness coverage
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
//! [`umbod::commands::doctor`] in A-4.  The seam is a pure inner function that
//! accepts `built_sha`, `built_dirty`, and `source_dir` as parameters;
//! `check_staleness` (the runtime path) calls it with the `env!`-embedded
//! constants, so runtime behaviour is unchanged.  Tests call the seam with
//! controlled inputs via a `tempfile` git repo.
//!
//! The `version_carries_sha` test uses the spawned binary (via
//! `CARGO_BIN_EXE_umbod`) for what the binary CAN show deterministically
//! without manipulating build constants.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use umbod::ux::color::ColorConfig;
use clap::Parser;
use umbod::cli::{Cli, Command as CliCommand, OutputMode};
use umbod::commands::doctor::{
    assess_staleness, assess_update, build_report_with, dir_on_path, parse_index, render, with_release_hint, DoctorReport, EnvReport,
    InstallReport, ToolsReport, UpdateReport, shadowed_by, staleness_exit, InstallSource,
    Staleness, UpdateStatus,
};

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
    let absent = "/tmp/__umbod_test_absent_source_dir_that_does_not_exist__";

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

/// Provenance: `umbod --version` output carries a 7+ character hex SHA.
///
/// Uses the spawned binary so the check covers the actual embedded constant
/// produced by `build.rs`, not a test fixture.
#[test]
fn version_carries_sha() {
    let output = Command::new(common::umbod_bin())
        .arg("--version")
        .output()
        .expect("spawn umbod --version");

    assert!(output.status.success(), "umbod --version must exit 0");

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
        "umbod --version must embed a 7+ char hex SHA; got: {stdout:?}"
    );
}

// ---------------------------------------------------------------------------
// Step 2 — STALE state (regression guard for the stale-binary hazard)
// ---------------------------------------------------------------------------

/// Add a second commit to the repo at `dir` so HEAD advances past the
/// initial commit SHA.  Returns the new full HEAD SHA.
fn advance_head(dir: &Path) -> String {
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git");
        assert!(status.success(), "git {:?} failed", args);
    };

    let extra = dir.join("extra.txt");
    fs::write(&extra, "change\n").expect("write extra");
    git(&["add", "extra.txt"]);
    git(&["commit", "-m", "second commit"]);

    head_sha(dir)
}

/// Regression guard: after a source commit without rebuild the doctor must
/// report `STALE` and the message must name `cargo install --path <source>`.
///
/// Simulates the stale-binary hazard from the plan: the binary was compiled
/// at SHA N, then the source repo advanced to SHA N+1, but the binary was
/// never rebuilt.  `umbod doctor` must catch this and exit non-zero.
///
/// `assess_staleness` is called with the original SHA (simulating the
/// compile-time embed) against a source repo whose HEAD has since advanced.
/// The `Stale` result maps to `UmbodError::Refused` (non-zero exit) per the
/// exit-code policy table in `doctor.rs`.
#[test]
fn doctor_stale_after_source_commit() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipping doctor_stale_after_source_commit: git CLI not on PATH");
        return;
    }

    let dir = tempdir().unwrap();
    // Initial commit — this SHA is "baked in" at build time.
    let built_sha_full = init_git_repo_with_commit(dir.path());
    let built_sha_short = built_sha_full[..7].to_owned();

    // Advance HEAD (simulating a source commit after the binary was built).
    let _new_sha = advance_head(dir.path());

    let source_dir = dir.path().to_str().unwrap();

    // The seam receives the OLD (stale) sha as the "built" value.
    let (staleness, message) =
        assess_staleness(&built_sha_short, "false", source_dir);

    assert_eq!(
        staleness,
        Staleness::Stale,
        "source HEAD advanced past built SHA => staleness must be Stale; message: {message}"
    );

    // The rebuild hint must name `cargo install --path <source_dir>`.
    assert!(
        message.contains("cargo install --path"),
        "STALE message must contain 'cargo install --path'; got: {message}"
    );
    assert!(
        message.contains(source_dir),
        "STALE message must name the source dir '{source_dir}'; got: {message}"
    );

    // Stale maps to UmbodError::Refused (non-zero) — guard that neither
    // of the exit-0 states is returned.
    assert_ne!(
        staleness,
        Staleness::Ok,
        "Stale must not be treated as Ok (exit-code regression guard)"
    );
    assert_ne!(
        staleness,
        Staleness::Warn,
        "Stale must not be treated as Warn (exit-code regression guard)"
    );
}

// ---------------------------------------------------------------------------
// Exit-code contract: `docs/cli.md` documents `7 (E_REFUSED)` for a stale or
// unknown binary. `run` builds its report from compile-time constants a test
// cannot steer, so the mapping is exercised through the `staleness_exit` seam.
// ---------------------------------------------------------------------------

#[test]
fn doctor_stale_maps_to_refused_exit_7() {
    let err = staleness_exit(Staleness::Stale, "rebuild: cargo install --path /x").unwrap_err();
    common::expect_refused(&err);
}

#[test]
fn doctor_unknown_maps_to_refused_exit_7() {
    let err = staleness_exit(Staleness::Unknown, "source not at /x").unwrap_err();
    common::expect_refused(&err);
}

#[test]
fn doctor_ok_and_warn_do_not_fail() {
    // A dirty build tree is documented as a warning, not a failure — exit 0.
    assert!(staleness_exit(Staleness::Ok, "up to date").is_ok());
    assert!(staleness_exit(Staleness::Warn, "built from a dirty tree").is_ok());
}

// ---------------------------------------------------------------------------
// Install source and PATH shadowing (pure seams, no network)
// ---------------------------------------------------------------------------

/// Join directories into a `PATH`-style string the platform understands.
fn path_of(dirs: &[&Path]) -> String {
    std::env::join_paths(dirs)
        .expect("join PATH")
        .into_string()
        .expect("utf8 PATH")
}

/// Create `<dir>/umbod` (an empty file) and return its path.
fn touch_umbod(dir: &Path) -> std::path::PathBuf {
    let p = dir.join(format!("umbod{}", std::env::consts::EXE_SUFFIX));
    fs::write(&p, b"").expect("write umbod stand-in");
    p
}

#[test]
fn install_source_from_build_str() {
    assert_eq!(InstallSource::from_build_str("registry"), InstallSource::Registry);
    assert_eq!(InstallSource::from_build_str("local"), InstallSource::Local);
    assert_eq!(InstallSource::from_build_str("unknown"), InstallSource::Unknown);
    // Anything unrecognised never claims a provenance.
    assert_eq!(InstallSource::from_build_str(""), InstallSource::Unknown);
    assert_eq!(InstallSource::from_build_str("Registry"), InstallSource::Unknown);
    assert_eq!(
        serde_json::to_string(&InstallSource::Registry).unwrap(),
        "\"registry\""
    );
}

#[test]
fn shadowed_by_finds_second_umbod() {
    let first = tempdir().unwrap();
    let mine = tempdir().unwrap();
    let other = touch_umbod(first.path());
    let me = touch_umbod(mine.path());

    // Another umbod comes first on PATH: it shadows the running binary.
    let found = shadowed_by(&path_of(&[first.path(), mine.path()]), &me);
    assert_eq!(found, Some(other));

    // The running binary is not on PATH at all: the PATH one still wins.
    let found = shadowed_by(&path_of(&[first.path()]), &me);
    assert_eq!(found, Some(first.path().join(format!("umbod{}", std::env::consts::EXE_SUFFIX))));
}

#[test]
fn shadowed_by_ignores_self() {
    let mine = tempdir().unwrap();
    let later = tempdir().unwrap();
    let empty = tempdir().unwrap();
    let me = touch_umbod(mine.path());
    touch_umbod(later.path());

    assert_eq!(shadowed_by(&path_of(&[mine.path()]), &me), None);
    // A copy behind the running binary shadows nothing.
    assert_eq!(shadowed_by(&path_of(&[mine.path(), later.path()]), &me), None);
    // No umbod on PATH at all.
    assert_eq!(shadowed_by(&path_of(&[empty.path()]), &me), None);
    assert_eq!(shadowed_by("", &me), None);
}

#[cfg(unix)]
#[test]
fn shadowed_by_treats_a_symlink_to_self_as_self() {
    let mine = tempdir().unwrap();
    let linkdir = tempdir().unwrap();
    let me = touch_umbod(mine.path());
    std::os::unix::fs::symlink(&me, linkdir.path().join("umbod")).unwrap();

    assert_eq!(shadowed_by(&path_of(&[linkdir.path()]), &me), None);
}

// ---------------------------------------------------------------------------
// Update lookup (pure seams: `parse_index` and `assess_update`; no network)
// ---------------------------------------------------------------------------

/// Build a sparse-index body from `(version, yanked)` pairs.
fn index_body(entries: &[(&str, bool)]) -> String {
    entries
        .iter()
        .map(|(v, y)| {
            format!(r#"{{"name":"umbod","vers":"{v}","deps":[],"cksum":"00","features":{{}},"yanked":{y}}}"#)
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn update_available() {
    let body = index_body(&[("0.13.0", false), ("0.14.0", false), ("0.14.1", false)]);
    let report = assess_update("0.14.0", parse_index(&body));
    assert_eq!(report.status, UpdateStatus::Available);
    assert_eq!(report.latest.as_deref(), Some("0.14.1"));
    assert_eq!(report.command.as_deref(), Some("cargo install umbod --locked"));
}

#[test]
fn update_current() {
    let body = index_body(&[("0.13.0", false), ("0.14.0", false)]);
    let report = assess_update("0.14.0", parse_index(&body));
    assert_eq!(report.status, UpdateStatus::Current);
    assert_eq!(report.latest.as_deref(), Some("0.14.0"));
    assert_eq!(report.command, None);

    assert!(report.message.contains("is the latest release"), "{}", report.message);

    // Installed ahead of everything published (a local pre-publish build):
    // still Current, but the message must not claim it is the latest release.
    let ahead = assess_update("0.15.0", parse_index(&body));
    assert_eq!(ahead.status, UpdateStatus::Current);
    assert_eq!(ahead.latest.as_deref(), Some("0.14.0"));
    assert!(
        ahead.message.contains("installed 0.15.0 is newer than the latest published 0.14.0"),
        "{}",
        ahead.message
    );
    assert!(!ahead.message.contains("is the latest release"), "{}", ahead.message);
}

/// An index with nothing installable is not evidence of being current.
#[test]
fn update_no_installable_release_is_unreachable() {
    let only_unusable = index_body(&[("0.14.0", true), ("0.15.0-rc.1", false)]);
    for body in ["", "\n\n", only_unusable.as_str()] {
        let report = assess_update("0.14.0", parse_index(body));
        assert_eq!(report.status, UpdateStatus::Unreachable, "body {body:?}");
        assert_eq!(report.message, "index lists no installable release");
        assert_eq!(report.latest, None);
        assert_eq!(report.command, None);
    }
}

#[test]
fn update_ignores_yanked_and_prerelease() {
    let body = index_body(&[
        ("0.14.0", false),
        ("0.14.1", true),
        ("0.15.0-rc.1", false),
        ("0.16.0-beta", true),
    ]);
    let versions = parse_index(&body).expect("well-formed index");
    let listed: Vec<String> = versions.iter().map(ToString::to_string).collect();
    assert_eq!(listed, vec!["0.14.0".to_owned()]);

    let report = assess_update("0.14.0", Ok(versions));
    assert_eq!(report.status, UpdateStatus::Current, "yanked and pre-release never advise an update");
}

#[test]
fn update_malformed_index_is_unreachable() {
    for bad in ["not json\n", "{\"vers\":\"0.14.0\"}\n{oops\n", "{\"vers\":\"banana\"}\n"] {
        let parsed = parse_index(bad);
        assert!(parsed.is_err(), "{bad:?} must not parse");
        let report = assess_update("0.14.0", parsed);
        assert_eq!(report.status, UpdateStatus::Unreachable);
        assert!(!report.message.is_empty());
        assert_eq!(report.command, None);
    }
}

#[test]
fn update_not_found_is_unreachable() {
    let report = assess_update("0.14.0", Err("crate not found on the index".to_owned()));
    assert_eq!(report.status, UpdateStatus::Unreachable, "a 404 is never Current");
    assert_eq!(report.latest, None);
    assert!(report.message.contains("not found"));
}

// ---------------------------------------------------------------------------
// Exit policy per install source, the local rebuild hint, the flag
// ---------------------------------------------------------------------------

/// A registry install has no source tree, so it can never be refused (exit 7).
#[test]
fn registry_install_never_exits_refused() {
    assert!(staleness_exit(
        Staleness::NotApplicable,
        "installed from crates.io; no source tree to compare"
    )
    .is_ok());
    assert_eq!(
        serde_json::to_string(&Staleness::NotApplicable).unwrap(),
        "\"not_applicable\""
    );
    // The four existing verdicts keep their wire names.
    for (verdict, wire) in [
        (Staleness::Ok, "ok"),
        (Staleness::Warn, "warn"),
        (Staleness::Stale, "stale"),
        (Staleness::Unknown, "unknown"),
    ] {
        assert_eq!(serde_json::to_string(&verdict).unwrap(), format!("\"{wire}\""));
    }
}

/// A stale local build is told both ways out: rebuild here, or take the release.
#[test]
fn local_stale_hint_names_both_commands() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipping local_stale_hint_names_both_commands: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let built = init_git_repo_with_commit(dir.path());
    advance_head(dir.path());
    let source_dir = dir.path().to_str().unwrap();

    let (staleness, message) = assess_staleness(&built[..7], "false", source_dir);
    assert_eq!(staleness, Staleness::Stale);
    assert!(message.contains(&format!("cargo install --path {source_dir}")), "{message}");
    assert!(message.contains("cargo install umbod --locked"), "{message}");
}

#[test]
fn dir_on_path_matches_entries_only() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    assert!(dir_on_path(&path_of(&[a.path(), b.path()]), b.path()));
    assert!(!dir_on_path(&path_of(&[a.path()]), b.path()));
    assert!(!dir_on_path("", b.path()));
}

/// Run `umbod doctor -F json` from a scratch directory and parse its stdout.
///
/// Always passes `--offline` or `UMBOD_OFFLINE`, so the spawned binary makes
/// no network call whatever its install source.
fn doctor_json(args: &[&str], offline_env: Option<&str>) -> serde_json::Value {
    let scratch = tempdir().unwrap();
    let mut cmd = Command::new(common::umbod_bin());
    cmd.args(["doctor", "-F", "json", "-C"])
        .arg(scratch.path())
        .args(args)
        .env_remove("UMBOD_OFFLINE");
    if let Some(v) = offline_env {
        cmd.env("UMBOD_OFFLINE", v);
    }
    let out = cmd.output().expect("spawn umbod doctor");
    let text = String::from_utf8(out.stdout).expect("utf8");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("doctor json: {e}\n{text}"))
}

#[test]
fn offline_flag_and_env_skip_the_lookup() {
    for (args, env) in [(vec!["--offline"], None), (vec!["-O"], None), (vec![], Some("1"))] {
        let v = doctor_json(&args, env);
        assert_eq!(v["update"]["status"], "skipped", "args {args:?} env {env:?}");
        assert!(v["install"]["source"].is_string());
        assert!(v["tools"]["git_on_path"].is_boolean());
        assert!(v["tools"]["cargo_bin_on_path"].is_boolean());
        assert!(v["staleness"].is_string() && v["env"].is_object());
    }
}

// ---------------------------------------------------------------------------
// Renderers: build `DoctorReport` values directly, assert on uncoloured text.
// Nothing here calls `build_report` or `fetch_latest`, so nothing opens a socket.
// ---------------------------------------------------------------------------

fn report_for(
    source: InstallSource,
    staleness: Staleness,
    staleness_message: &str,
    update: UpdateReport,
) -> DoctorReport {
    DoctorReport {
        install: InstallReport {
            source,
            version: "0.14.0".to_owned(),
            binary: "/home/u/.cargo/bin/umbod".to_owned(),
            shadowed_by: None,
        },
        update,
        tools: ToolsReport { git_on_path: true, cargo_bin_on_path: true },
        staleness,
        staleness_message: staleness_message.to_owned(),
        env: EnvReport {
            pi_branch: "main".to_owned(),
            agent_identity_set: true,
            current_branch: "main".to_owned(),
            on_pi_branch: true,
        },
    }
}

fn human(report: &DoctorReport) -> String {
    render(report, OutputMode::Human, &ColorConfig::disabled())
}

#[test]
fn render_registry_available() {
    let update = assess_update(
        "0.14.0",
        parse_index(&index_body(&[("0.14.0", false), ("0.15.0", false)])),
    );
    let mut report = report_for(
        InstallSource::Registry,
        Staleness::NotApplicable,
        "installed from crates.io; no source tree to compare",
        update,
    );
    report.install.shadowed_by = Some("/usr/local/bin/umbod".to_owned());

    let text = human(&report);
    assert!(!text.contains('\x1b'), "disabled colour must emit no escapes");
    for needle in [
        "Install",
        "source: registry",
        "version: 0.14.0",
        "shadowed-by: /usr/local/bin/umbod",
        "Update",
        "status: available",
        "latest: 0.15.0",
        "command: cargo install umbod --locked",
        "Staleness",
        "status: not applicable",
        "no source tree to compare",
        "Environment",
        "Tools",
        "git: on PATH",
    ] {
        assert!(text.contains(needle), "human render lacks {needle:?}:\n{text}");
    }
    assert!(!text.contains("built-from"), "a registry install has no commit to show");

    let llm = render(&report, OutputMode::Llm, &ColorConfig::disabled());
    for needle in ["Install", "Update", "Tools", "not_applicable", "latest", "0.15.0"] {
        assert!(llm.contains(needle), "llm render lacks {needle:?}:\n{llm}");
    }
}

#[test]
fn render_registry_unreachable() {
    let update = assess_update("0.14.0", Err("crate not found on the index".to_owned()));
    let report = report_for(
        InstallSource::Registry,
        Staleness::NotApplicable,
        "installed from crates.io; no source tree to compare",
        update,
    );

    let text = human(&report);
    assert!(text.contains("status: unreachable"), "{text}");
    assert!(text.contains("reason: crate not found on the index"), "{text}");
    assert!(!text.contains("command:"), "no update command when nothing is available");
    assert!(!text.contains("latest:"), "{text}");

    let llm = render(&report, OutputMode::Llm, &ColorConfig::disabled());
    assert!(llm.contains("unreachable") && llm.contains("crate not found on the index"), "{llm}");
}

#[test]
fn render_local_skipped() {
    let report = report_for(
        InstallSource::Local,
        Staleness::Ok,
        "binary is up to date",
        UpdateReport::skipped("local build"),
    );

    let text = human(&report);
    assert!(text.contains("source: local"), "{text}");
    assert!(text.contains("status: skipped"), "{text}");
    assert!(text.contains("reason: local build"), "{text}");
    assert!(text.contains("status: ok"), "{text}");
    assert!(text.contains("built-from:") && text.contains("source-dir:"), "{text}");

    let llm = render(&report, OutputMode::Llm, &ColorConfig::disabled());
    assert!(llm.contains("skipped") && llm.contains("local build"), "{llm}");
}

#[test]
fn json_keeps_staleness_and_env_keys() {
    let report = report_for(
        InstallSource::Registry,
        Staleness::NotApplicable,
        "installed from crates.io; no source tree to compare",
        UpdateReport::skipped("offline: crates.io lookup skipped"),
    );
    let v: serde_json::Value =
        serde_json::from_str(&render(&report, OutputMode::Json, &ColorConfig::disabled()))
            .expect("json render parses");

    // Existing keys and shapes, unchanged.
    assert_eq!(v["staleness"], "not_applicable");
    assert!(v["staleness_message"].is_string());
    assert_eq!(v["env"]["pi_branch"], "main");
    assert_eq!(v["env"]["agent_identity_set"], true);
    assert_eq!(v["env"]["current_branch"], "main");
    assert_eq!(v["env"]["on_pi_branch"], true);
    // Additive keys.
    assert_eq!(v["install"]["source"], "registry");
    assert_eq!(v["install"]["version"], "0.14.0");
    assert!(v["install"]["shadowed_by"].is_null());
    assert_eq!(v["update"]["status"], "skipped");
    assert_eq!(v["tools"]["git_on_path"], true);
    assert_eq!(v["tools"]["cargo_bin_on_path"], true);
    let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys.len(),
        6,
        "exactly staleness, staleness_message, env, install, update, tools: {keys:?}"
    );
}

// ---------------------------------------------------------------------------
// The offline flag reaches the command, and the registry branch honours it.
// ---------------------------------------------------------------------------

/// Parse `umbod doctor <args>` and return the `offline` field.
fn parsed_offline(args: &[&str]) -> bool {
    let mut argv = vec!["umbod", "doctor"];
    argv.extend_from_slice(args);
    match Cli::try_parse_from(argv).expect("doctor args parse").command {
        CliCommand::Doctor { offline } => offline,
        other => panic!("not Doctor: {other:?}"),
    }
}

/// `UMBOD_OFFLINE` is process-global, so everything that reads it lives in
/// this one test and runs sequentially.
#[test]
fn doctor_offline_flag_and_env_parse() {
    std::env::remove_var("UMBOD_OFFLINE");
    assert!(!parsed_offline(&[]), "absent: lookup on");
    assert!(parsed_offline(&["--offline"]));
    assert!(parsed_offline(&["-O"]));

    std::env::set_var("UMBOD_OFFLINE", "1");
    assert!(parsed_offline(&[]), "UMBOD_OFFLINE=1: offline");
    std::env::set_var("UMBOD_OFFLINE", "true");
    assert!(parsed_offline(&[]));
    std::env::set_var("UMBOD_OFFLINE", "maybe");
    assert!(parsed_offline(&[]), "an unknown value fails safe to offline");
    std::env::set_var("UMBOD_OFFLINE", "");
    assert!(!parsed_offline(&[]), "empty: lookup on");
    std::env::set_var("UMBOD_OFFLINE", "0");
    assert!(!parsed_offline(&[]));
    std::env::set_var("UMBOD_OFFLINE", "false");
    assert!(!parsed_offline(&[]));
    std::env::remove_var("UMBOD_OFFLINE");
}

fn install_of(source: InstallSource) -> InstallReport {
    InstallReport {
        source,
        version: "0.14.0".to_owned(),
        binary: "/x/umbod".to_owned(),
        shadowed_by: None,
    }
}

fn versions(list: &[&str]) -> Vec<semver::Version> {
    list.iter().map(|v| semver::Version::parse(v).unwrap()).collect()
}

/// Registry + offline: update is Skipped and `fetch` is never called.
#[test]
fn registry_offline_skips_and_never_fetches() {
    let scratch = tempdir().unwrap();
    let report = build_report_with(
        scratch.path(),
        install_of(InstallSource::Registry),
        true,
        || panic!("offline must not call fetch"),
    )
    .unwrap();
    assert_eq!(report.update.status, UpdateStatus::Skipped);
    assert_eq!(report.staleness, Staleness::NotApplicable);
    assert_eq!(report.install.source, InstallSource::Registry);
}

/// Registry + online: the injected lookup decides the update verdict, and
/// staleness stays NotApplicable (exit 0) whatever it says.
#[test]
fn registry_online_uses_the_lookup() {
    let scratch = tempdir().unwrap();
    let run = |fetch: Result<Vec<_>, String>| {
        build_report_with(scratch.path(), install_of(InstallSource::Registry), false, move || fetch)
            .unwrap()
    };

    let newer = run(Ok(versions(&["0.14.0", "0.15.0"])));
    assert_eq!(newer.update.status, UpdateStatus::Available);
    assert_eq!(newer.update.latest.as_deref(), Some("0.15.0"));
    assert_eq!(newer.staleness, Staleness::NotApplicable);

    let same = run(Ok(versions(&["0.13.0", "0.14.0"])));
    assert_eq!(same.update.status, UpdateStatus::Current);

    let failed = run(Err("crate not found on the index".to_owned()));
    assert_eq!(failed.update.status, UpdateStatus::Unreachable);
    for r in [&newer, &same, &failed] {
        assert!(staleness_exit(r.staleness, &r.staleness_message).is_ok());
    }
}

/// A local or unknown build never consults the index, offline or not.
#[test]
fn local_and_unknown_never_fetch() {
    let scratch = tempdir().unwrap();
    for source in [InstallSource::Local, InstallSource::Unknown] {
        for offline in [false, true] {
            let report = build_report_with(scratch.path(), install_of(source), offline, || {
                panic!("{source:?} must not call fetch")
            })
            .unwrap();
            assert_eq!(report.update.status, UpdateStatus::Skipped);
            assert_ne!(report.staleness, Staleness::NotApplicable);
        }
    }
}

/// An unknown install source with no findable source tree is pointed at the release.
#[test]
fn unknown_source_hint_names_the_release_install() {
    let hinted = with_release_hint(Staleness::Unknown, "source not at /x".to_owned());
    assert!(hinted.starts_with("source not at /x"), "{hinted}");
    assert!(hinted.contains("cargo install umbod --locked"), "{hinted}");

    for other in [Staleness::Ok, Staleness::Warn, Staleness::Stale, Staleness::NotApplicable] {
        assert_eq!(with_release_hint(other, "m".to_owned()), "m", "{other:?} passes through");
    }
}
