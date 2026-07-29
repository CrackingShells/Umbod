//! CLI-level end-to-end scenario harness — thin `#[test]`-per-script
//! wrapper around `tests/e2e/*.sh`.
//!
//! Cargo only compiles top-level `tests/*.rs`; the scenario scripts
//! under `tests/e2e/` are plain bash and stay inert to `cargo build`
//! (they are invoked as subprocesses here). This file is what keeps
//! the harness from rotting unnoticed — a shell script nobody runs is
//! a shell script nobody notices breaking — while every script also
//! stays independently runnable for debugging:
//! `bash tests/e2e/01_pi_lifecycle.sh target/release/umbod`.
//!
//! Each scenario receives the Cargo-built binary's absolute path via
//! `env!("CARGO_BIN_EXE_umbod")` (the same idiom `tests/cmd_questions.rs`
//! uses for its own subprocess test) as `$1`, and is driven with
//! `Command::new("bash")` (the same idiom `tests/roadmap_integration.rs`
//! uses to shell out to `dirtree-rdm.sh`), asserting on exit status and
//! printing the FULL captured stdout/stderr on failure — a bare "exit
//! code 1" does not tell you which command in a nine-step session
//! actually broke.
//!
//! `04_scope_discipline` and `05_phantom_dirty_gate` are `#[ignore]`d:
//! both are authored to FAIL against the current (unfixed) binary —
//! that failure is the campaign's entry evidence for the two defects
//! under test (see the scripts' own headers for the full reproduction
//! and reasoning). Ignoring them keeps `cargo test` green for every
//! other agent working in this tree concurrently, while the scripts
//! themselves remain runnable by hand to observe the failure directly.
//! Un-ignore each one from the migration leaf that lands its fix:
//! `begin_cycle_scope_discipline.md` for `04_scope_discipline`,
//! `ack_fix.md` for `05_phantom_dirty_gate`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Directory containing the scenario scripts, resolved relative to
/// this test file's own manifest directory so the test works
/// regardless of the process's current working directory.
fn e2e_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("e2e")
}

/// Run `tests/e2e/<name>` with the Cargo-built `umbod` binary as `$1`,
/// panicking with the full captured stdout/stderr if the script does
/// not exit 0.
fn run_scenario(name: &str) {
    let script = e2e_dir().join(name);
    assert!(
        script.is_file(),
        "scenario script missing: {}",
        script.display()
    );
    let umbod_bin = env!("CARGO_BIN_EXE_umbod");
    let output = Command::new("bash")
        .arg(&script)
        .arg(umbod_bin)
        .output()
        .unwrap_or_else(|err| panic!("failed to spawn bash for {name}: {err}"));

    assert!(
        output.status.success(),
        "scenario {name} failed (exit {:?})\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn e2e_01_pi_lifecycle() {
    run_scenario("01_pi_lifecycle.sh");
}

#[test]
fn e2e_02_full_cycle() {
    run_scenario("02_full_cycle.sh");
}

#[test]
fn e2e_03_multi_cycle() {
    run_scenario("03_multi_cycle.sh");
}

/// Authored red: FAILS against the current binary (Defect B — see the
/// script header). Ignored so `cargo test` stays green for concurrent
/// agents; un-ignore once `begin_cycle_scope_discipline.md` lands the
/// fix (`run_scenario` will then observe the script pass).
#[test]
#[ignore = "authored red: Defect B (scope-discipline leak) — expected to fail \
            until begin_cycle_scope_discipline.md lands; run by hand with \
            `bash tests/e2e/04_scope_discipline.sh target/release/umbod`"]
fn e2e_04_scope_discipline() {
    run_scenario("04_scope_discipline.sh");
}

/// Authored red: FAILS against the current binary (Defect A — see the
/// script header). Ignored so `cargo test` stays green for concurrent
/// agents; un-ignore once `ack_fix.md` lands the fix (`run_scenario`
/// will then observe the script pass).
#[test]
#[ignore = "authored red: Defect A (phantom-dirty index) — expected to fail \
            until ack_fix.md lands; run by hand with \
            `bash tests/e2e/05_phantom_dirty_gate.sh target/release/umbod`"]
fn e2e_05_phantom_dirty_gate() {
    run_scenario("05_phantom_dirty_gate.sh");
}
