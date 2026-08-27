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
//! `04_scope_discipline` (Defect B) is no longer ignored:
//! `begin_cycle_scope_discipline.md` landed the fix
//! (`begin_cycle::commit_paths` now routes through
//! `git_ops::commit_scoped`, which builds the commit tree from a fresh
//! scratch index seeded from `HEAD` rather than the live on-disk
//! index), so the scenario now passes.
//!
//! `05_phantom_dirty_gate` (Defect A) is no longer ignored:
//! `ack_fix.md` landed the fix (`ack`'s commit step now routes through
//! `git_ops::commit_scoped`, which refreshes the on-disk index after
//! committing), so the scenario now passes.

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

/// Defect B (scope-discipline leak) fixed by
/// `begin_cycle_scope_discipline.md`: `begin_cycle::commit_paths` now
/// routes through `git_ops::commit_scoped`, which builds the commit
/// tree from a fresh scratch index seeded from `HEAD` rather than the
/// live on-disk index, so unrelated staged content can no longer ride
/// into the protocol commit.
#[test]
fn e2e_04_scope_discipline() {
    run_scenario("04_scope_discipline.sh");
}

/// Defect A (phantom-dirty index) fixed by `ack_fix.md`: `ack`'s
/// commit step now routes through `git_ops::commit_scoped`, which
/// refreshes the on-disk index after committing. This is the PI's
/// reported symptom, executed directly against the real binary.
#[test]
fn e2e_05_phantom_dirty_gate() {
    run_scenario("05_phantom_dirty_gate.sh");
}

/// PI+agent `answer`/`ask --revise` session, added by the v0.8.0
/// questions-CRUD campaign: crosses the same PI-on-main /
/// agent-on-topic-branch process boundary `02_full_cycle.sh` exercises
/// for begin-cycle/finish-cycle, but for the question mutation verbs
/// (`umbod answer`'s fill/dismiss/clear modes and `umbod ask --revise`)
/// that no in-process test can reach across a real branch switch.
#[test]
fn e2e_06_questions_answer_dismiss() {
    run_scenario("06_questions_answer_dismiss.sh");
}

/// `umbod project` + `umbod discover` end-to-end, added by the
/// v0.9.0 Project API campaign: a multi-step session against the same
/// on-disk `projects.toml` across several fresh `umbod` processes
/// (preview-vs-`--confirm` agreement, a later mutation observing an
/// earlier one's persisted state) plus the Project API's defining
/// seam — a root-consuming command (`status`) reached via
/// `--project NAME` from a cwd nowhere near the registered root — none
/// of which the in-process handler tests
/// (`tests/cmd_project.rs`/`tests/cmd_discover.rs`/
/// `tests/cmd_root_resolution.rs`) can observe, since each of their
/// assertions spawns its own single fresh process.
#[test]
fn e2e_07_project_discover() {
    run_scenario("07_project_discover.sh");
}

/// v0.9.2 exit-code campaign's process-boundary proof
/// (`__roadmap__/umbod-v0-9-2-exit-codes/`): every other leaf in that
/// campaign asserts a `UmbodError` variant in-process and trusts
/// `main::format_error` to translate it to the right `$?`; this
/// scenario is the only one that runs the compiled binary as a real
/// subprocess and reads the exit status a shell caller would actually
/// see, for the not-found (4), refused (7), bad-argument (8) and
/// schema-invalid (2) categories, plus the two live regressions R01
/// recorded at exit 15 before this campaign.
#[test]
fn e2e_08_exit_codes() {
    run_scenario("08_exit_codes.sh");
}
