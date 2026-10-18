//! Integration tests for `umbod questions [-t PATTERN] [-i PATTERN]
//! [--status ...] [--show ...] [--full]` (read-only dashboard).
//!
//! Tests cover:
//! - default (bare) invocation lists the digest, open-only, across topics;
//! - `--status` selects the 3-way status set (a matrix test proves each
//!   value shows exactly its own rows, and `all` shows every row);
//! - `-t`/`-i` pattern filters restrict the listing;
//! - JSON mode emits the expected schema with a 3-way `status` field;
//! - `--show` never changes `--json`/`--format llm` output (3-angle
//!   parity: a single value, across several filter combinations, and
//!   under `--format llm`);
//! - `--full` renders full-prompt cards, narrowed by `--show` the same
//!   way the table is (`question` keeps the prompt, `answer` keeps the
//!   answer body/placeholder and — since the tombstone travels with the
//!   answer half — the dismissal reason), and never changes
//!   `--json`/`--format llm` output for any `--show` value;
//! - the cross product of `pair|question|answer` x `table|cards` (six
//!   combinations) each renders exactly its own halves, checked against
//!   real content from the mixed-status fixture rather than shape alone;
//! - empty matches yield a banner row.
//!
//! The former write-mode tests (`--answer`/`--overwrite`/`--append`),
//! including the vacuous overwrite/append-conflict test that only
//! exercised clap's unrecognized-arg error, are gone: that
//! functionality moved to `umbod answer`, covered in
//! `tests/cmd_answer.rs`.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::shared::questions::{run_questions_to, QuestionsReadArgs};
use umbod::commands::shared::questions_view::ShowMode;
use umbod::questions::QuestionStatus;
use umbod::state::TopicState;
use umbod::ux::color::ColorConfig;

fn make_handoff(
    root: &Path,
    slug: &str,
    cycle: u32,
    outcome: &str,
    next_decision: &str,
) {
    let dir = root
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{cycle:03}"));
    fs::create_dir_all(&dir).unwrap();
    let handoff = format!(
        "---\n\
         cycle: {cycle}\n\
         topic: {slug}\n\
         artifacts: []\n\
         roadmap_refs: []\n\
         next_decision: {next_decision:?}\n\
         outcome: {outcome}\n\
         ---\n\
         body\n",
    );
    fs::write(dir.join("HANDOFF.md"), handoff).unwrap();
    fs::write(dir.join("WORKLOG.md"), "wlog\n").unwrap();
    fs::write(dir.join("ARTIFACTS.md"), "art\n").unwrap();
}

/// Lay out a synthetic topic with a custom QUESTIONS.md body.
fn make_topic_with_questions(root: &Path, slug: &str, state: TopicState, questions_md: &str) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(&common::default_status(slug, state)).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), questions_md).unwrap();
}

fn run_to_string(root: &Path, args: &QuestionsReadArgs, mode: OutputMode) -> String {
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(root, args, mode, &color, &mut buf).expect("questions must succeed");
    String::from_utf8(buf).expect("utf-8 output")
}

/// Same as [`run_to_string`] but expects failure and returns the error.
fn run_expect_err(root: &Path, args: &QuestionsReadArgs, mode: OutputMode) -> anyhow::Error {
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(root, args, mode, &color, &mut buf).expect_err("questions must fail")
}

const Q_OPEN_ALPHA: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*answer:*

## Q-002 batch size?
*asked: cycle-002*
*answer:* 32 fits.
";

const Q_OPEN_BETA: &str = "\
# Questions

## Q-001 cell line?
*asked: cycle-001*
*answer:*
";

const Q_NONE: &str = "# Questions\n";

/// One row per status — the fixture the `--status`/`--show` parity
/// tests need: an all-open fixture would make those checks tautological
/// (nothing to hide), so this carries ≥1 open, ≥1 answered, and ≥1
/// dismissed row.
const Q_MIXED: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*answer:*

## Q-002 batch size?
*asked: cycle-002*
*answer:* 32 fits.

## Q-003 cell line?
*asked: cycle-003*
*dismissed: superseded by Q-010 \u{2014} PI, 2026-01-01*
*answer:*
";

// ===========================================================================
// Exit-code contract: documented failures on the read path
// ===========================================================================
//
// v0.9.2 shared_read_errors leaf. `build_digest_row`'s `parse_questions`
// call used to discard the typed `QuestionsError` behind a bare
// `.with_context(...)?`, so a malformed QUESTIONS.md fell through to
// E_INTERNAL/15 instead of the E_SCHEMA/2 that `ask`/`answer` already
// produce for the identical parse failure. The name of the first test
// below is EXACT — it is the filter step 2's consistency check binds on.

#[test]
fn questions_malformed_is_schema_invalid() {
    let dir = tempdir().unwrap();
    // Section header present but no `*answer:*` line — `QuestionsError::MissingAnswer`,
    // the same malformation `questions_parser_rejects_missing_answer_line`
    // (tests/questions_parser.rs) exercises against the parser directly.
    make_topic_with_questions(
        dir.path(),
        "broken",
        TopicState::Active,
        "## Q-001 a?\n*asked: cycle-001*\nbut no answer line\n",
    );
    let err = run_expect_err(dir.path(), &QuestionsReadArgs::default(), OutputMode::Human);
    let umbod_err = common::expect_schema_invalid(&err);
    // Messaging rule: the refusal states the fault and names QUESTIONS.md;
    // it prescribes no umbod command.
    let msg = umbod_err.to_string();
    assert!(msg.contains("QUESTIONS.md"), "must name the file: {msg}");
    assert!(!msg.contains("umbod "), "must not name a umbod command: {msg}");
}

#[test]
fn questions_digest_mode_enumerate_topics_missing_threads_dir_is_not_found() {
    let dir = tempdir().unwrap();
    // No `__threads__/` at all — bare invocation stays in digest mode.
    let err = run_expect_err(dir.path(), &QuestionsReadArgs::default(), OutputMode::Human);
    common::expect_not_found(&err);
}

#[test]
fn questions_table_mode_enumerate_topics_missing_threads_dir_is_not_found() {
    let dir = tempdir().unwrap();
    // A `-t` pattern forces the flat-table dispatch branch, which
    // enumerates topics at its own call site distinct from the digest
    // branch's.
    let args = QuestionsReadArgs {
        topic_pattern: Some("anything".to_owned()),
        ..QuestionsReadArgs::default()
    };
    let err = run_expect_err(dir.path(), &args, OutputMode::Human);
    common::expect_not_found(&err);
}

// ===========================================================================
// Default / digest
// ===========================================================================

#[test]
fn cmd_questions_default_lists_open_across_topics() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let out = run_to_string(dir.path(), &QuestionsReadArgs::default(), OutputMode::Json);
    // Both open questions present.
    assert!(out.contains("alpha"), "alpha topic missing: {out}");
    assert!(out.contains("Q-001"), "Q-001 missing: {out}");
    assert!(out.contains("dtype budget?"), "alpha Q-001 prompt missing: {out}");
    assert!(out.contains("beta"), "beta topic missing: {out}");
    assert!(out.contains("cell line?"), "beta Q-001 prompt missing: {out}");
    // The answered alpha Q-002 must be filtered out.
    assert!(!out.contains("batch size?"), "answered question must be hidden: {out}");
}

#[test]
fn questions_digest_when_no_filter() {
    // Bare `umbod questions` (no flags) renders the digest — per-topic
    // grouping with next_decision and open-only questions.
    //
    // `Q_OPEN_ALPHA`'s Q-001 carries no explicit `*priority:*` line, so
    // it parses as `hard` (the legacy-question default) and is open —
    // meaning the persisted `active` state must render as the *derived*
    // `blocked` overlay here, not the raw persisted state.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_handoff(dir.path(), "alpha", 1, "open", "address dtype budget");

    let out = run_to_string(dir.path(), &QuestionsReadArgs::default(), OutputMode::Json);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let arr = v.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1, "one topic row");
    let row = &arr[0];
    assert_eq!(row["topic"].as_str(), Some("alpha"));
    assert_eq!(
        row["state"].as_str(),
        Some("blocked"),
        "an open hard question must derive the digest state as blocked, not the raw \
         persisted `active`; got: {row}",
    );
    assert_eq!(row["next_decision"].as_str(), Some("address dtype budget"));
    assert_eq!(row["latest_cycle"].as_u64(), Some(1));
    let qs = row["open_questions"].as_array().unwrap();
    assert_eq!(qs.len(), 1, "only open questions in digest");
    assert_eq!(qs[0]["id"].as_str(), Some("Q-001"));
    assert!(row["stall_message"].is_null());
}

#[test]
fn questions_digest_active_with_no_open_hard_questions_stays_active() {
    let dir = tempdir().unwrap();
    const Q_SOFT_ONLY: &str = "\
# Questions

## Q-001 nice-to-know?
*asked: cycle-001*
*priority: soft*
*answer:*
";
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_SOFT_ONLY);

    let out = run_to_string(dir.path(), &QuestionsReadArgs::default(), OutputMode::Json);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let row = &v.as_array().unwrap()[0];
    assert_eq!(
        row["state"].as_str(),
        Some("active"),
        "a soft-only open question must not derive a blocked state; got: {row}",
    );
}

// ===========================================================================
// -t / -i pattern filters
// ===========================================================================

#[test]
fn cmd_questions_topic_pattern_restricts_listing() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let args = QuestionsReadArgs {
        topic_pattern: Some("alpha".to_owned()),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    assert!(out.contains("alpha"), "alpha must show");
    assert!(!out.contains("beta"), "beta must not show: {out}");
    assert!(!out.contains("cell line?"), "beta question must not show: {out}");
}

#[test]
fn cmd_questions_id_pattern_restricts_listing() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let args = QuestionsReadArgs {
        id_pattern: Some("Q-002".to_owned()),
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 1, "only Q-002 should match: {arr:?}");
    assert_eq!(arr[0]["id"].as_str(), Some("Q-002"));
}

/// Fixture spanning two "decades" of sub-100 zero-padded ids
/// (`Q-001`..`Q-009`, `Q-010`..`Q-015`), all open — the id-pattern
/// zero-padding collision this leaf fixes only manifests when a
/// project's ids never reach three digits (see
/// `matcher::padded_id_hint`'s doc): `Q-1` as a plain pattern is a
/// prefix test against the canonical id, and no id here starts with
/// the literal string `Q-1`, even though `Q-001` is the id a caller
/// typing `Q-1` almost certainly means.
fn q_fifteen_open() -> String {
    let mut md = String::from("# Questions\n\n");
    for n in 1..=15u32 {
        md.push_str(&format!(
            "## Q-{n:03} question number {n}?\n*asked: cycle-001*\n*answer:*\n\n",
        ));
    }
    md
}

#[test]
fn cmd_questions_bare_sub_100_id_pattern_empty_with_zero_pad_hint() {
    // The three-case table from the leaf spec, case 1: `-i Q-1` matches
    // nothing (no id starts with the literal `Q-1`), but padding it
    // lands on `Q-001`, which IS present — the empty banner must name it.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, &q_fifteen_open());

    let args = QuestionsReadArgs {
        id_pattern: Some("Q-1".to_owned()),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("(no questions match"), "expected empty banner: {out}");
    assert!(out.contains("did you mean"), "hint wording missing: {out}");
    assert!(out.contains("Q-001"), "hint must name Q-001: {out}");
}

#[test]
fn cmd_questions_zero_padded_decade_pattern_matches_normally_no_hint() {
    // Case 2: `-i Q-01` is a real prefix hit (selects the `01x` decade)
    // — it must show its 6 rows and carry no hint at all.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, &q_fifteen_open());

    let args = QuestionsReadArgs {
        id_pattern: Some("Q-01".to_owned()),
        ..Default::default()
    };
    let json = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&json).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 6, "Q-01 must match Q-010..Q-015: {arr:?}");

    let human = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(!human.contains("did you mean"), "no hint expected on a real hit: {human}");
    assert!(!human.contains("no questions match"), "must not be empty: {human}");
}

#[test]
fn cmd_questions_unmatchable_id_pattern_empty_without_hint() {
    // Case 3: `-i Q-999` matches nothing, and no amount of padding
    // would help either (no such question exists) — empty banner,
    // no hint.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, &q_fifteen_open());

    let args = QuestionsReadArgs {
        id_pattern: Some("Q-999".to_owned()),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("(no questions match"), "expected empty banner: {out}");
    assert!(!out.contains("did you mean"), "padding Q-999 helps nothing: {out}");
}

#[test]
fn cmd_questions_zero_pad_hint_identical_in_table_and_cards() {
    // The hint must appear identically whether or not `--full` is
    // passed — a hint only visible in one of the two human shapes would
    // be its own inconsistency.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, &q_fifteen_open());

    let table_args = QuestionsReadArgs {
        id_pattern: Some("Q-1".to_owned()),
        ..Default::default()
    };
    let table_out = run_to_string(dir.path(), &table_args, OutputMode::Human);

    let cards_args = QuestionsReadArgs {
        full: true,
        ..table_args
    };
    let cards_out = run_to_string(dir.path(), &cards_args, OutputMode::Human);

    // Cards carry a "Questions" document title the compact table
    // doesn't, so compare the banner line itself, not the whole
    // rendered document.
    fn banner_line(s: &str) -> &str {
        s.lines()
            .find(|l| l.contains("no questions match"))
            .expect("banner line must be present")
    }
    assert_eq!(
        banner_line(&table_out),
        banner_line(&cards_out),
        "empty-result banner (incl. hint) must be identical between table and cards: \
         table={table_out:?} cards={cards_out:?}",
    );
}

#[test]
fn cmd_questions_zero_pad_hint_never_leaks_into_json_or_llm() {
    // `--json`/`--format llm` are machine faces: the hint is
    // human-composition only.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, &q_fifteen_open());

    let args = QuestionsReadArgs {
        id_pattern: Some("Q-1".to_owned()),
        ..Default::default()
    };
    let json = run_to_string(dir.path(), &args, OutputMode::Json);
    assert_eq!(json.trim(), "[]", "empty table JSON must stay a bare array: {json}");

    let llm = run_to_string(dir.path(), &args, OutputMode::Llm);
    assert!(!llm.contains("did you mean"), "LLM output must never carry the hint: {llm}");
    assert!(!llm.contains("Q-001"), "LLM output must not name the suggested id either: {llm}");
}

#[test]
fn cmd_questions_unknown_topic_yields_empty_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        topic_pattern: Some("ghost".to_owned()),
        ..Default::default()
    };
    // The banner is human/LLM prose, not part of the JSON contract
    // (an empty match serialises to a bare `[]`); render human here.
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

#[test]
fn cmd_questions_empty_questions_files_yields_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_NONE);
    make_topic_with_questions(dir.path(), "beta", TopicState::Active, Q_NONE);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

// ===========================================================================
// --status
// ===========================================================================

#[test]
fn cmd_questions_status_matrix_each_value_shows_exactly_its_rows() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    for (status, expect_id) in [
        (QuestionStatus::Open, "Q-001"),
        (QuestionStatus::Answered, "Q-002"),
        (QuestionStatus::Dismissed, "Q-003"),
    ] {
        let args = QuestionsReadArgs {
            status: vec![status],
            ..Default::default()
        };
        let out = run_to_string(dir.path(), &args, OutputMode::Json);
        let v: Value = serde_json::from_str(&out).unwrap();
        let arr = v.as_array().unwrap();
        assert_eq!(
            arr.len(),
            1,
            "--status {} must show exactly one row: {arr:?}",
            status.label(),
        );
        assert_eq!(arr[0]["id"].as_str(), Some(expect_id));
        assert_eq!(arr[0]["status"].as_str(), Some(status.label()));
    }
}

#[test]
fn cmd_questions_status_all_shows_every_row() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).unwrap();
    let arr = v.as_array().unwrap();
    assert_eq!(arr.len(), 3, "all three statuses must show: {arr:?}");
}

#[test]
fn cmd_questions_status_answered_hides_open_and_dismissed() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Answered],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    assert!(out.contains("batch size?"), "answered Q must show: {out}");
    assert!(!out.contains("dtype budget?"), "open Q must be hidden: {out}");
    assert!(!out.contains("cell line?"), "dismissed Q must be hidden: {out}");
}

#[test]
fn cmd_questions_cli_status_flag_parses_comma_and_repeatable_and_all() {
    // Exercises the clap `Vec<QuestionStatusArg>` wiring itself (comma
    // delimiter + repeatable + the `all` alias) — every other test in
    // this file drives `QuestionsReadArgs` directly and never touches
    // clap parsing.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    for args in [
        vec!["questions", "--status", "open,answered"],
        vec!["questions", "--status", "open", "--status", "answered"],
        vec!["questions", "--status", "all"],
    ] {
        let output = Command::new(common::umbod_bin())
            .args(&args)
            .current_dir(dir.path())
            .output()
            .expect("spawn umbod");
        assert!(
            output.status.success(),
            "umbod {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    // The three retired flags must exit non-zero (clap "unexpected
    // argument").
    for retired in ["--open", "--answered", "--all"] {
        let output = Command::new(common::umbod_bin())
            .args(["questions", retired])
            .current_dir(dir.path())
            .output()
            .expect("spawn umbod");
        assert!(
            !output.status.success(),
            "umbod questions {retired} must be retired (non-zero exit)",
        );
    }
}

// ===========================================================================
// JSON schema
// ===========================================================================

#[test]
fn cmd_questions_json_emits_array_with_status_field() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let arr = v.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1, "expected one open question row");
    let row = &arr[0];
    assert_eq!(row["topic"].as_str(), Some("alpha"));
    assert_eq!(row["id"].as_str(), Some("Q-001"));
    assert_eq!(row["status"].as_str(), Some("open"));
    assert_eq!(row["asked_cycle"].as_u64(), Some(1));
    assert!(row["answer"].is_null(), "open question answer is null: {row}");
    assert!(row["dismissed_reason"].is_null());
}

#[test]
fn cmd_questions_json_answered_filter_includes_answer_text() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Answered],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let arr = v.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1);
    let row = &arr[0];
    assert_eq!(row["id"].as_str(), Some("Q-002"));
    assert_eq!(row["status"].as_str(), Some("answered"));
    assert!(
        row["answer"].as_str().unwrap_or("").contains("32 fits"),
        "answer text should be preserved: {row}"
    );
}

#[test]
fn cmd_questions_json_dismissed_row_carries_tombstone_fields() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Dismissed],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).unwrap();
    let row = &v.as_array().unwrap()[0];
    assert_eq!(row["status"].as_str(), Some("dismissed"));
    assert_eq!(row["dismissed_reason"].as_str(), Some("superseded by Q-010"));
    assert_eq!(row["dismissed_date"].as_str(), Some("2026-01-01"));
    assert_eq!(row["dismissed_by"].as_str(), Some("PI"));
}

#[test]
fn cmd_questions_human_table_includes_header_columns() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    for col in ["topic", "id", "prompt", "asked", "answer", "status"] {
        assert!(out.contains(col), "header `{col}` missing: {out}");
    }
    assert!(out.contains("(1 question)"), "footer count missing: {out}");
}

#[test]
fn questions_table_topic_state_derives_blocked_for_open_hard_question() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        topic_pattern: Some("alpha".to_owned()),
        status: vec![QuestionStatus::Open],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Json);
    let v: Value = serde_json::from_str(&out).unwrap();
    let arr = v.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1, "one open hard question row");
    assert_eq!(
        arr[0]["topic_state"].as_str(),
        Some("blocked"),
        "topic_state must derive blocked for an active topic with an open hard \
         question; got: {arr:?}",
    );
}

#[test]
fn questions_table_when_filtered() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let args = QuestionsReadArgs {
        topic_pattern: Some("alpha".to_owned()),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("topic"), "header topic column: {out}");
    assert!(out.contains("id"), "header id column: {out}");
    assert!(out.contains("prompt"), "header prompt column: {out}");
    assert!(out.contains("dtype budget?"), "alpha Q-001 prompt: {out}");
    assert!(!out.contains("cell line?"), "beta must be filtered: {out}");
    assert!(out.contains("question"), "footer missing: {out}");
}

// ===========================================================================
// --show — render axis and machine-face parity
// ===========================================================================

#[test]
fn cmd_questions_show_question_drops_answer_column_human() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Answered],
        show: Some(ShowMode::Question),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("batch size?"), "prompt must still render: {out}");
    assert!(!out.contains("32 fits"), "answer text must be hidden under --show question: {out}");
}

#[test]
fn cmd_questions_show_answer_open_row_renders_placeholder_human() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open],
        show: Some(ShowMode::Answer),
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(!out.contains("dtype budget?"), "prompt must be hidden under --show answer: {out}");
    assert!(
        out.contains("(no answer registered)"),
        "open row must render the placeholder under --show answer: {out}",
    );
}

#[test]
fn cmd_questions_show_json_byte_identical_single_value() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let base_args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let base = run_to_string(dir.path(), &base_args, OutputMode::Json);

    for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
        let args = QuestionsReadArgs {
            show: Some(show),
            ..base_args.clone()
        };
        let with_show = run_to_string(dir.path(), &args, OutputMode::Json);
        assert_eq!(
            base, with_show,
            "--json must be byte-identical regardless of --show={show:?}",
        );
    }
}

#[test]
fn cmd_questions_show_json_byte_identical_across_filters() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let filter_combos: Vec<QuestionsReadArgs> = vec![
        QuestionsReadArgs {
            status: vec![QuestionStatus::Open],
            ..Default::default()
        },
        QuestionsReadArgs {
            status: vec![QuestionStatus::Answered],
            ..Default::default()
        },
        QuestionsReadArgs {
            status: vec![QuestionStatus::Dismissed],
            ..Default::default()
        },
        QuestionsReadArgs {
            status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
            topic_pattern: Some("alpha".to_owned()),
            ..Default::default()
        },
    ];

    for base_args in filter_combos {
        let base = run_to_string(dir.path(), &base_args, OutputMode::Json);
        for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
            let args = QuestionsReadArgs {
                show: Some(show),
                ..base_args.clone()
            };
            let with_show = run_to_string(dir.path(), &args, OutputMode::Json);
            assert_eq!(
                base, with_show,
                "--json parity broke for {base_args:?} under --show={show:?}",
            );
        }
    }
}

#[test]
fn cmd_questions_show_llm_byte_identical() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let base_args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let base = run_to_string(dir.path(), &base_args, OutputMode::Llm);

    for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
        let args = QuestionsReadArgs {
            show: Some(show),
            ..base_args.clone()
        };
        let with_show = run_to_string(dir.path(), &args, OutputMode::Llm);
        assert_eq!(
            base, with_show,
            "--format llm must be byte-identical regardless of --show={show:?}",
        );
    }
}

/// Cross-product gate: each of the six `pair|question|answer` x
/// `table|cards` combinations renders exactly its own halves.
///
/// This is the test whose absence let the original defect ship: `--show
/// question --full` and `--show answer --full` used to render
/// identically (both printed the prompt AND the answer) because the
/// cards path ignored `--show` entirely. Asserts on real content from
/// [`Q_MIXED`] (an answered row's answer text, a dismissed row's
/// reason, the open row's prompt text) rather than structural shape, so
/// it cannot pass vacuously the way an all-open fixture would.
#[test]
fn cmd_questions_show_full_cross_product_renders_own_halves() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let base_args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };

    // Table shape (`--full` absent): unchanged pre-existing contract —
    // `--show` toggles the prompt/answer columns; dismissal reason never
    // appears in the table regardless of `--show`.
    for (show, expect_prompt, expect_answer) in [
        (ShowMode::Pair, true, true),
        (ShowMode::Question, true, false),
        (ShowMode::Answer, false, true),
    ] {
        let args = QuestionsReadArgs {
            show: Some(show),
            full: false,
            ..base_args.clone()
        };
        let out = run_to_string(dir.path(), &args, OutputMode::Human);
        assert_eq!(
            out.contains("dtype budget?"),
            expect_prompt,
            "table --show {show:?}: prompt presence mismatch: {out}",
        );
        assert_eq!(
            out.contains("32 fits"),
            expect_answer,
            "table --show {show:?}: answer presence mismatch: {out}",
        );
    }

    // Cards shape (`--full` present): the fixed defect. `--show question`
    // keeps the prompt and drops both the answer section and the
    // dismissal section; `--show answer` drops the prompt and keeps the
    // answer section plus the dismissal section (the tombstone travels
    // with the answer half); `--show pair` keeps everything.
    for (show, expect_prompt, expect_answer_section, expect_dismissal) in [
        (ShowMode::Pair, true, true, true),
        (ShowMode::Question, true, false, false),
        (ShowMode::Answer, false, true, true),
    ] {
        let args = QuestionsReadArgs {
            show: Some(show),
            full: true,
            ..base_args.clone()
        };
        let out = run_to_string(dir.path(), &args, OutputMode::Human);
        assert_eq!(
            out.contains("dtype budget?"),
            expect_prompt,
            "cards --show {show:?}: prompt presence mismatch: {out}",
        );
        assert_eq!(
            out.contains("32 fits"),
            expect_answer_section,
            "cards --show {show:?}: answer text presence mismatch: {out}",
        );
        assert_eq!(
            out.contains("superseded by Q-010"),
            expect_dismissal,
            "cards --show {show:?}: dismissal reason presence mismatch: {out}",
        );
    }
}

// ===========================================================================
// --full cards view
// ===========================================================================

/// A prompt long enough to force a wrap at typical `COLUMNS` widths (>60
/// chars) used by the structural `--full` human-output tests.
const LONG_PROMPT: &str =
    "should we use float32 or bfloat16 for the training run given the current memory budget on the cluster";

const Q_LONG_PROMPT: &str = "\
# Questions

## Q-001 should we use float32 or bfloat16 for the training run given the current memory budget on the cluster
*asked: cycle-003*
*answer:*
";

#[test]
fn cmd_questions_full_human_renders_cards_not_table() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_LONG_PROMPT);

    // Deterministic wrap width for the test. No other test in this
    // binary reads or sets COLUMNS, so this does not race under the
    // default multi-threaded test runner.
    std::env::set_var("COLUMNS", "60");
    let args = QuestionsReadArgs {
        topic_pattern: Some("alpha".to_owned()),
        full: true,
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    std::env::remove_var("COLUMNS");

    assert!(out.contains("Q-001"), "question id must appear: {out}");
    for word in LONG_PROMPT.split_whitespace() {
        assert!(out.contains(word), "word `{word}` missing: {out}");
    }
    assert!(out.contains("▏"), "gutter glyph must appear in cards view: {out}");
    assert!(
        !out.contains("topic  id  prompt"),
        "must not contain table-style glued headers: {out}",
    );
    assert!(
        !out.lines().any(|l| l.contains(LONG_PROMPT)),
        "long prompt must be wrapped across lines, not on one line: {out}",
    );
}

#[test]
fn cmd_questions_full_renders_answer_body_and_dismissal_reason() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        full: true,
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("32 fits"), "answered row's answer body must render in cards: {out}");
    assert!(
        out.contains("superseded by Q-010"),
        "dismissed row's dismissal reason must render in cards: {out}",
    );
    assert!(
        out.contains("(no answer registered)"),
        "open row's answer section must show the placeholder in cards: {out}",
    );
}

#[test]
fn cmd_questions_full_empty_result_yields_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        topic_pattern: Some("ghost".to_owned()),
        full: true,
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Human);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

#[test]
fn cmd_questions_full_json_byte_identical_to_non_full() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let base_args = QuestionsReadArgs {
        topic_pattern: Some("alpha".to_owned()),
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let without_full = run_to_string(dir.path(), &base_args, OutputMode::Json);
    for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
        let with_full = run_to_string(
            dir.path(),
            &QuestionsReadArgs {
                show: Some(show),
                full: true,
                ..base_args.clone()
            },
            OutputMode::Json,
        );
        assert_eq!(
            without_full, with_full,
            "--json output must be byte-identical with and without --full under --show={show:?}",
        );
    }
}

#[test]
fn cmd_questions_full_json_byte_identical_across_filters() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    for status in [QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed] {
        let base_args = QuestionsReadArgs {
            status: vec![status],
            ..Default::default()
        };
        let without_full = run_to_string(dir.path(), &base_args, OutputMode::Json);
        for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
            let with_full = run_to_string(
                dir.path(),
                &QuestionsReadArgs {
                    show: Some(show),
                    full: true,
                    ..base_args.clone()
                },
                OutputMode::Json,
            );
            assert_eq!(
                without_full, with_full,
                "--json parity broke for status={status:?} under --show={show:?}",
            );
        }
    }
}

#[test]
fn cmd_questions_full_llm_byte_identical_to_non_full() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_MIXED);

    let base_args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open, QuestionStatus::Answered, QuestionStatus::Dismissed],
        ..Default::default()
    };
    let without_full = run_to_string(dir.path(), &base_args, OutputMode::Llm);
    for show in [ShowMode::Pair, ShowMode::Question, ShowMode::Answer] {
        let with_full = run_to_string(
            dir.path(),
            &QuestionsReadArgs {
                show: Some(show),
                full: true,
                ..base_args.clone()
            },
            OutputMode::Llm,
        );
        assert_eq!(
            without_full, with_full,
            "--format llm output must be byte-identical with and without --full under --show={show:?}",
        );
    }
}

// ===========================================================================
// --format llm read tests
// ===========================================================================

#[test]
fn cmd_questions_llm_digest_is_uncoloured() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string(dir.path(), &QuestionsReadArgs::default(), OutputMode::Llm);
    assert!(
        !out.contains('\x1b'),
        "LLM digest must contain no ANSI escapes; got: {out:?}",
    );
    assert!(out.contains("alpha"), "topic slug must appear: {out}");
    assert!(out.contains("dtype budget?"), "open Q must appear: {out}");
    assert!(!out.contains("batch size?"), "answered Q must not appear: {out}");
}

#[test]
fn cmd_questions_llm_table_is_uncoloured() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let args = QuestionsReadArgs {
        status: vec![QuestionStatus::Open],
        ..Default::default()
    };
    let out = run_to_string(dir.path(), &args, OutputMode::Llm);
    assert!(
        !out.contains('\x1b'),
        "LLM table must contain no ANSI escapes; got: {out:?}",
    );
    assert!(out.contains("alpha"), "topic must appear: {out}");
    assert!(out.contains("dtype budget?"), "open Q must appear: {out}");
}

#[test]
fn cmd_questions_llm_soft_question_has_tag() {
    const Q_SOFT: &str = "\
# Questions

## Q-001 how many epochs?
*asked: cycle-001*
*priority: soft*
*answer:*
";
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_SOFT);

    let out = run_to_string(dir.path(), &QuestionsReadArgs::default(), OutputMode::Llm);
    assert!(
        out.contains("[soft]"),
        "soft question must have [soft] tag in LLM digest; got: {out:?}",
    );
}
