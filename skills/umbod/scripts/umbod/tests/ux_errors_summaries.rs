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

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::tempdir;
use umbod::ux::error::UmbodError;
use umbod::ux::render::doc::RETIRED_GLYPHS;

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

/// Spawn `umbod <args>` from `cwd` and capture (exit_code, stdout, stderr).
fn run_umbod(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(common::umbod_bin())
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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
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
    for &g in RETIRED_GLYPHS {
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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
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
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let (code, _stdout, stderr) = run_umbod(dir.path(), &["--json", "pause", "ghost"]);
    assert_ne!(code, 0, "pause on unknown topic must exit non-zero");
    let line = stderr.lines().last().expect("at least one stderr line");
    let v: Value = serde_json::from_str(line).expect("stderr line must be JSON");
    assert_eq!(v["ok"], false);
    assert!(v["code"].is_string());
    assert!(v["error"].is_string());
}

// ---------------------------------------------------------------------------
// 3. `answer --clear` detail cap (v0.8.1 patch) — human capped, machine full
// ---------------------------------------------------------------------------
//
// Regression coverage for the bug this patch fixes: `answer --clear` on a
// dismissed-and-answered question names the revealed answer in
// `MutationOutcome::detail`, and `render_summary` composes
// `<from -> to> - <detail>`. Before the `SummaryArgs::details_cap` fix, a
// long answer (the real-world trigger was a 1942-character usd-bio answer)
// turned the human summary into one unreadable line. `--json`/`--format
// llm` must keep carrying the full text throughout — the cap is a
// human-terminal-legibility affordance only (canon
// `00-guidelines_v0.md` line 222).

/// A revealed-answer body long enough to force truncation under the
/// 60-char `HumanRenderer::DEFAULT_MAX_COL_WIDTH` cap, deliberately
/// containing an em-dash to stand in for the stray-em-dash symptom
/// reported against the real usd-bio answer.
const LONG_ANSWER: &str = "We evaluated three candidate approaches — A, B, and C — \
and settled on B because it best balances latency against operational cost.";

/// Drive `init` -> `ask` -> `answer` -> `answer --dismiss` -> `answer
/// --clear` on a fresh topic, returning the new question's id (as
/// minted by `ask --json`) so the caller can run `answer --clear` under
/// whichever output mode it wants to assert on.
fn seed_dismissed_and_answered_question(dir: &Path) -> String {
    let (code, _stdout, stderr) = run_umbod(dir, &["init", "demo"]);
    assert_eq!(code, 0, "init failed: {stderr}");

    let (code, stdout, stderr) = run_umbod(dir, &["--json", "ask", "-t", "demo", "why B?"]);
    assert_eq!(code, 0, "ask failed: {stderr}");
    let ask_line = stdout.lines().last().expect("ask --json prints one line");
    let ask_out: Value = serde_json::from_str(ask_line).expect("ask --json must be valid JSON");
    let id = ask_out["q_id"].as_str().expect("q_id must be a string").to_owned();

    let (code, _stdout, stderr) = run_umbod(dir, &["answer", "-t", "demo", "-i", &id, LONG_ANSWER]);
    assert_eq!(code, 0, "answer failed: {stderr}");

    let (code, _stdout, stderr) = run_umbod(dir, &["answer", "-t", "demo", "--dismiss", "-i", &id]);
    assert_eq!(code, 0, "answer --dismiss failed: {stderr}");

    id
}

#[test]
fn ux_summary_answer_clear_human_caps_revealed_answer_with_ascii_ellipsis() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let id = seed_dismissed_and_answered_question(dir.path());

    let (code, stdout, stderr) =
        run_umbod(dir.path(), &["--no-color", "answer", "-t", "demo", "--clear", "-i", &id]);
    assert_eq!(code, 0, "answer --clear failed: {stderr}");
    let line = stdout.lines().last().expect("at least one line");

    assert!(
        line.contains("dismissed") && line.contains("answered"),
        "summary must still encode the transition: {line:?}"
    );
    assert!(
        line.ends_with("..."),
        "capped human detail must end in the ASCII ellipsis: {line:?}"
    );
    assert!(
        !line.contains(LONG_ANSWER),
        "human summary must NOT contain the full revealed answer: {line:?}"
    );
    assert!(
        !line.contains('…'),
        "human summary must never contain the retired Unicode ellipsis: {line:?}"
    );
    // The whole line — gutter, verb_object, transition, and the capped
    // detail together — must stay comfortably terminal-width, not blow
    // up into the ~2000-character line the real usd-bio bug produced.
    assert!(
        line.chars().count() < 200,
        "human summary line must stay short even for a long revealed answer: {} chars",
        line.chars().count()
    );
}

#[test]
fn ux_summary_answer_clear_llm_and_json_carry_full_revealed_answer() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    // Separate sandboxes per output mode: `answer --clear` is a one-shot
    // mutation (a second `--clear` on an already-cleared question
    // refuses with `NothingToClear`), so each mode needs its own
    // dismissed-and-answered question to clear.
    let llm_dir = tempdir().unwrap();
    let _llm_repo = common::init_repo_with_main_commit(llm_dir.path());
    let llm_id = seed_dismissed_and_answered_question(llm_dir.path());
    let (code, stdout, stderr) = run_umbod(
        llm_dir.path(),
        &["--no-color", "--format", "llm", "answer", "-t", "demo", "--clear", "-i", &llm_id],
    );
    assert_eq!(code, 0, "answer --clear --format llm failed: {stderr}");
    assert!(
        stdout.contains(LONG_ANSWER),
        "LLM-mode summary must carry the full revealed answer: {stdout:?}"
    );

    let json_dir = tempdir().unwrap();
    let _json_repo = common::init_repo_with_main_commit(json_dir.path());
    let json_id = seed_dismissed_and_answered_question(json_dir.path());
    let (code, stdout, stderr) = run_umbod(
        json_dir.path(),
        &["--json", "answer", "-t", "demo", "--clear", "-i", &json_id],
    );
    assert_eq!(code, 0, "answer --clear --json failed: {stderr}");
    let line = stdout.lines().last().expect("at least one line");
    let v: Value = serde_json::from_str(line).expect("summary line must be JSON");
    let detail = v["details"]["detail"].as_str().expect("details.detail must be a string");
    assert!(
        detail.contains(LONG_ANSWER),
        "--json summary must carry the full revealed answer: {detail:?}"
    );
}
