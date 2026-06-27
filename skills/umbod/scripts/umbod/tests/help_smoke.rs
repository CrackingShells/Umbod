//! Help-output smoke tests for the `umbod` CLI.
//!
//! Validates that `umbod --help` plus `umbod <subcmd> --help` for every
//! subcommand exit 0 and produce non-empty stdout. This catches clap derive
//! mistakes (duplicate names, malformed enum tags, broken help-heading
//! attributes) without exercising any business logic.
//!
//! Each test spawns the `umbod` binary Cargo builds for this test run
//! (`CARGO_BIN_EXE_umbod`), so `cargo test` is self-contained.

use std::path::PathBuf;
use std::process::Command;

/// Return the path to the `umbod` binary under test, via Cargo's
/// `CARGO_BIN_EXE_umbod` (the freshly-built binary for the current profile).
fn umbod_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_umbod"))
}

/// Invoke `umbod <args...>` and return (exit-success, stdout-len).
fn run(args: &[&str]) -> (bool, usize) {
    let output = Command::new(umbod_bin())
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build --release` first");
    let success = output.status.success();
    (success, output.stdout.len())
}

/// Assert that `umbod <args...> --help` exits 0 with non-empty stdout.
fn assert_help_renders(args: &[&str]) {
    let mut argv: Vec<&str> = args.to_vec();
    argv.push("--help");
    let (ok, stdout_len) = run(&argv);
    assert!(
        ok,
        "umbod {:?} --help exited non-zero (expected 0)",
        args
    );
    assert!(
        stdout_len > 0,
        "umbod {:?} --help produced empty stdout",
        args
    );
}

/// The full set of subcommand names exercised by [`subcommand_help_renders`].
///
/// Listed inline (rather than parsed from `--help`) so a clap regression that
/// silently drops a subcommand fails the test instead of shrinking the
/// expectation.
const SUBCOMMANDS: &[&str] = &[
    // PI lifecycle
    "init",
    "pause",
    "resume",
    "reopen",
    "close",
    "priority",
    // PI read
    "status",
    "show",
    "next",
    "validate",
    "repair",
    "log",
    "search-reports",
    // PI signaling
    "ack",
    "inbox",
    "questions",
    // LLM cycle
    "wake",
    "diff",
    "begin-cycle",
    "finish-cycle",
    "abort-cycle",
    // LLM signaling
    "ask",
    "inbox-ack",
];

#[test]
fn help_smoke_top_level() {
    assert_help_renders(&[]);
}

#[test]
fn help_smoke_version() {
    let (ok, stdout_len) = run(&["--version"]);
    assert!(ok, "umbod --version exited non-zero");
    assert!(stdout_len > 0, "umbod --version produced empty stdout");
}

#[test]
fn help_smoke_each_subcommand() {
    for sub in SUBCOMMANDS {
        assert_help_renders(&[sub]);
    }
}

#[test]
fn help_smoke_subcommand_count() {
    // Hard fail-loud guard: 23 distinct subcommands after retiring `asks`
    // (see roadmap leaf consolidate_questions_dashboard.md Step 2).
    assert_eq!(
        SUBCOMMANDS.len(),
        23,
        "subcommand list drifted from the leaf spec"
    );
}
