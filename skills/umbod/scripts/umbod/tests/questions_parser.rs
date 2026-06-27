//! Integration tests for `questions::parse_questions`,
//! `count_open_at`, `next_q_id`, `append_question`, and `set_answer`.

use std::fs;
use tempfile::tempdir;
use umbod::questions::{
    append_question, count_open_at, count_open_hard_at, format_q_id, next_q_id, parse_questions,
    parse_questions_from_str, set_answer, AnswerMode, QuestionPriority, QuestionsError,
};

// --- format_q_id ------------------------------------------------------------

#[test]
fn questions_parser_format_q_id_pads_to_three() {
    assert_eq!(format_q_id(1), "Q-001");
    assert_eq!(format_q_id(99), "Q-099");
    assert_eq!(format_q_id(100), "Q-100");
    assert_eq!(format_q_id(1000), "Q-1000");
}

// --- parse_questions: happy path -------------------------------------------

#[test]
fn questions_parser_parses_canonical_layout() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "# Questions\n\n\
## Q-001 disulfide pattern matches knot?\n\
*asked: cycle-002*\n\
*answer:*\n\
\n\
## Q-002 binding-assay concentration range?\n\
*asked: cycle-003*\n\
*answer:* 1 nM to 10 µM, log-spaced. — PI, 2026-05-04\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 2);

    assert_eq!(qs[0].id, "Q-001");
    assert_eq!(qs[0].asked_cycle, Some(2));
    assert_eq!(qs[0].prompt, "disulfide pattern matches knot?");
    assert!(qs[0].answer.is_none());
    assert!(qs[0].is_open());

    assert_eq!(qs[1].id, "Q-002");
    assert_eq!(qs[1].asked_cycle, Some(3));
    assert_eq!(qs[1].prompt, "binding-assay concentration range?");
    assert_eq!(
        qs[1].answer.as_deref(),
        Some("1 nM to 10 µM, log-spaced. — PI, 2026-05-04")
    );
    assert!(!qs[1].is_open());
}

#[test]
fn questions_parser_open_when_answer_block_whitespace_only() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*answer:*    \n   \n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert!(qs[0].is_open(), "answer with only whitespace must be open");
}

#[test]
fn questions_parser_multiline_answer_preserved() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*answer:* first line\nsecond line\nthird line\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(
        qs[0].answer.as_deref(),
        Some("first line\nsecond line\nthird line")
    );
}

#[test]
fn questions_parser_asked_cycle_optional() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a question?\n*answer:* yes\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].asked_cycle, None);
}

#[test]
fn questions_parser_missing_file_returns_empty() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let qs = parse_questions(&path).unwrap();
    assert!(qs.is_empty());
}

// --- malformed-section error paths -----------------------------------------

#[test]
fn questions_parser_rejects_missing_answer_line() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*asked: cycle-001*\nbut no answer line\n";
    fs::write(&path, raw).unwrap();
    let err = parse_questions(&path).unwrap_err();
    assert!(matches!(err, QuestionsError::MissingAnswer { .. }), "got: {err:?}");
}

#[test]
fn questions_parser_rejects_missing_prompt() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let err = parse_questions(&path).unwrap_err();
    assert!(matches!(err, QuestionsError::MissingPrompt { .. }), "got: {err:?}");
}

#[test]
fn questions_parser_rejects_duplicate_id() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 first?\n*answer:*\n\n## Q-001 second?\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let err = parse_questions(&path).unwrap_err();
    assert!(matches!(err, QuestionsError::DuplicateId { .. }), "got: {err:?}");
}

#[test]
fn questions_parser_canonicalizes_unpadded_id() {
    // `## Q-1` is accepted but normalized to `Q-001`.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-1 a?\n*answer:* yes\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].id, "Q-001");
}

// --- count_open ------------------------------------------------------------

#[test]
fn questions_parser_count_open_zero_for_missing_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    assert_eq!(count_open_at(&path).unwrap(), 0);
}

#[test]
fn questions_parser_count_open_mixed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*answer:*\n\n## Q-002 b?\n*answer:* yes\n\n## Q-003 c?\n*answer:*   \n";
    fs::write(&path, raw).unwrap();
    assert_eq!(count_open_at(&path).unwrap(), 2);
}

// --- next_q_id -------------------------------------------------------------

#[test]
fn questions_parser_next_q_id_starts_at_001() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    assert_eq!(next_q_id(&path).unwrap(), "Q-001");
}

#[test]
fn questions_parser_next_q_id_increments_max() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*answer:*\n\n## Q-005 b?\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    assert_eq!(next_q_id(&path).unwrap(), "Q-006");
}

#[test]
fn questions_parser_next_q_id_pads_below_thousand() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-099 a?\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    assert_eq!(next_q_id(&path).unwrap(), "Q-100");
}

#[test]
fn questions_parser_next_q_id_no_pad_above_thousand() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-999 a?\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    assert_eq!(next_q_id(&path).unwrap(), "Q-1000");
}

// --- append_question -------------------------------------------------------

#[test]
fn questions_parser_append_creates_file_with_heading() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let new_id =
        append_question(&path, "first question?", Some(2), QuestionPriority::Hard).unwrap();
    assert_eq!(new_id, "Q-001");
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.starts_with("# Questions\n"), "got: {raw:?}");
    assert!(raw.contains("## Q-001 first question?"));
    assert!(raw.contains("*asked: cycle-2*"));
    assert!(raw.contains("*priority: hard*"));
    assert!(raw.contains("*answer:*"));
}

#[test]
fn questions_parser_append_increments_id() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let id1 = append_question(&path, "first?", Some(1), QuestionPriority::Hard).unwrap();
    let id2 = append_question(&path, "second?", Some(2), QuestionPriority::Hard).unwrap();
    let id3 = append_question(&path, "third?", None, QuestionPriority::Hard).unwrap();
    assert_eq!(id1, "Q-001");
    assert_eq!(id2, "Q-002");
    assert_eq!(id3, "Q-003");

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 3);
    assert_eq!(qs[2].asked_cycle, None);
    assert_eq!(qs[2].prompt, "third?");
}

#[test]
fn questions_parser_append_round_trip_via_strict_parser() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    append_question(&path, "what dtype?", Some(2), QuestionPriority::Hard).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].id, "Q-001");
    assert_eq!(qs[0].prompt, "what dtype?");
    assert_eq!(qs[0].asked_cycle, Some(2));
    assert_eq!(qs[0].priority, QuestionPriority::Hard);
    assert!(qs[0].is_open());
}

// --- priority field --------------------------------------------------------

#[test]
fn questions_parser_priority_line_parsed_as_soft() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*priority: soft*\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].priority, QuestionPriority::Soft);
    assert!(qs[0].is_open());
    assert!(!qs[0].is_open_hard(), "soft open Q must not gate FSM");
}

#[test]
fn questions_parser_priority_line_parsed_as_hard() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*priority: hard*\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].priority, QuestionPriority::Hard);
    assert!(qs[0].is_open_hard());
}

#[test]
fn questions_parser_missing_priority_defaults_to_hard() {
    // Legacy QUESTIONS.md authored before the priority field existed:
    // the parser must default to `Hard` so the original blocking
    // semantic survives the upgrade.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*asked: cycle-1*\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(
        qs[0].priority,
        QuestionPriority::Hard,
        "absent priority line must default to Hard"
    );
    assert!(qs[0].is_open_hard(), "legacy open Q must still gate FSM");
}

#[test]
fn questions_parser_unknown_priority_label_falls_back_to_hard() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "## Q-001 a?\n*priority: medium*\n*answer:*\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(
        qs[0].priority,
        QuestionPriority::Hard,
        "unknown label must not silently demote to soft"
    );
}

#[test]
fn questions_parser_count_open_hard_excludes_soft() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "\
## Q-001 a?\n*priority: hard*\n*answer:*\n\n\
## Q-002 b?\n*priority: soft*\n*answer:*\n\n\
## Q-003 c?\n*priority: soft*\n*answer:* yes\n";
    fs::write(&path, raw).unwrap();
    assert_eq!(count_open_at(&path).unwrap(), 2, "all open Qs counted");
    assert_eq!(
        count_open_hard_at(&path).unwrap(),
        1,
        "only hard open Qs gate the FSM"
    );
}

#[test]
fn questions_parser_append_records_soft_priority_line() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    append_question(&path, "soft?", Some(1), QuestionPriority::Soft).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("*priority: soft*"),
        "soft priority line missing; got: {raw}"
    );
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs[0].priority, QuestionPriority::Soft);
}

// --- parse_questions_from_str ----------------------------------------------

#[test]
fn questions_parser_from_str_parses_in_memory() {
    use std::path::Path;
    let raw = "## Q-001 inline?\n*answer:* sure\n";
    let qs = parse_questions_from_str(Path::new("<mem>"), raw).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].id, "Q-001");
    assert_eq!(qs[0].answer.as_deref(), Some("sure"));
}

// --- set_answer: fixed today string for determinism -------------------------

/// Fixed date string used in all set_answer tests for deterministic
/// signature assertions.
const TODAY: &str = "2026-06-04";

// --- set_answer: fill open --------------------------------------------------

#[test]
fn set_answer_fills_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 dtype budget?\n*asked: cycle-001*\n*answer:*\n\n",
    )
    .unwrap();

    set_answer(&path, "Q-001", "use float32 everywhere", AnswerMode::FillOpen, TODAY).unwrap();

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert!(!qs[0].is_open(), "question must now be answered");
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("use float32 everywhere"), "answer text missing: {ans}");
    assert!(ans.contains("— PI, 2026-06-04"), "PI signature missing: {ans}");
}

// --- set_answer: refuse already-answered without mode -----------------------

#[test]
fn set_answer_refuses_answered_without_mode() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 dtype budget?\n*answer:* float32 — PI, 2026-05-01\n\n",
    )
    .unwrap();

    let err = set_answer(&path, "Q-001", "new answer", AnswerMode::FillOpen, TODAY).unwrap_err();
    assert!(
        matches!(err, QuestionsError::AlreadyAnswered { .. }),
        "expected AlreadyAnswered, got: {err:?}",
    );
}

// --- set_answer: overwrite replaces existing answer -------------------------

#[test]
fn set_answer_overwrite_replaces() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 dtype budget?\n*answer:* float32 — PI, 2026-05-01\n\n",
    )
    .unwrap();

    set_answer(&path, "Q-001", "revised: bfloat16", AnswerMode::Overwrite, TODAY).unwrap();

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("revised: bfloat16"), "new answer missing: {ans}");
    assert!(ans.contains("— PI, 2026-06-04"), "new signature missing: {ans}");
    assert!(!ans.contains("float32"), "old answer must be replaced: {ans}");
}

// --- set_answer: append concatenates and round-trips -----------------------

#[test]
fn set_answer_append_concatenates_and_reparses() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    // Pre-seed with an answered question (first answer line inline on *answer:*).
    fs::write(
        &path,
        "# Questions\n\n## Q-001 dtype budget?\n*answer:* float32 — PI, 2026-05-01\n\n",
    )
    .unwrap();

    set_answer(&path, "Q-001", "update: also check bfloat16", AnswerMode::Append, TODAY).unwrap();

    // Re-parse and confirm both lines survived.
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1, "still one question after append");
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("float32"), "original line must remain: {ans}");
    assert!(ans.contains("update: also check bfloat16"), "appended line missing: {ans}");
    assert!(ans.contains("— PI, 2026-06-04"), "appended signature missing: {ans}");
}

// --- set_answer: unknown id errors ------------------------------------------

#[test]
fn set_answer_unknown_id_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 dtype budget?\n*answer:*\n\n",
    )
    .unwrap();

    let err = set_answer(&path, "Q-099", "nope", AnswerMode::FillOpen, TODAY).unwrap_err();
    assert!(
        matches!(err, QuestionsError::QuestionNotFound { .. }),
        "expected QuestionNotFound, got: {err:?}",
    );
}

// --- set_answer: stamps PI signature -----------------------------------------

#[test]
fn set_answer_stamps_pi_signature() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 what dtype?\n*answer:*\n\n",
    )
    .unwrap();

    set_answer(&path, "Q-001", "float32", AnswerMode::FillOpen, TODAY).unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    // The em-dash signature must appear verbatim.
    assert!(
        raw.contains("float32 \u{2014} PI, 2026-06-04"),
        "em-dash signature not found in: {raw}",
    );
}
