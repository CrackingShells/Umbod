//! Integration tests for `questions::parse_questions`,
//! `count_open_at`, `next_q_id`, `append_question`, and `apply_mutation`
//! (the dismissed-status model rebuild: `QuestionStatus`, `Dismissal`,
//! `Mutation`, `MutationOutcome`).

use std::fs;
use std::path::Path;
use tempfile::tempdir;
use umbod::questions::{
    apply_mutation, append_question, count_open_at, count_open_hard_at, format_id, format_q_id,
    mint_next_id, next_q_id, parse_questions, parse_questions_from_str, AnswerMode, DismissActor,
    Mutation, MutationContext, QuestionPriority, QuestionStatus, QuestionsError,
};
use umbod::topics::next_entry_key;

// --- format_q_id / format_id / mint_next_id ---------------------------------

#[test]
fn questions_parser_format_q_id_pads_to_three() {
    assert_eq!(format_q_id(1), "Q-001");
    assert_eq!(format_q_id(99), "Q-099");
    assert_eq!(format_q_id(100), "Q-100");
    assert_eq!(format_q_id(1000), "Q-1000");
}

/// Shared pad: `format_q_id` is a thin `Q-` wrapper over `format_id`,
/// and the INBOX entry-key index (`N-`) reuses the same helper — no
/// second pad copy in the crate.
#[test]
fn questions_parser_format_id_shared_pad_used_by_both_prefixes() {
    assert_eq!(format_id("Q-", 1), "Q-001");
    assert_eq!(format_id("N-", 1), "N-001");
    assert_eq!(format_id("N-", 99), "N-099");
    assert_eq!(format_id("N-", 100), "N-100");
    assert_eq!(format_id("N-", 1000), "N-1000");
    // format_q_id is exactly the `Q-` wrapper of the shared helper.
    for rank in [1u32, 7, 99, 100, 1000, 10_000] {
        assert_eq!(format_q_id(rank), format_id("Q-", rank));
    }
}

/// Shared mint: `mint_next_id` is the single max+1 rule; both `next_q_id`
/// and the INBOX `next_entry_key` call it (no second mint copy).
#[test]
fn questions_parser_mint_next_id_shared_by_q_and_n_keys() {
    assert_eq!(mint_next_id("Q-", std::iter::empty()), "Q-001");
    assert_eq!(mint_next_id("N-", std::iter::empty()), "N-001");
    assert_eq!(mint_next_id("Q-", [1, 5]), "Q-006");
    assert_eq!(mint_next_id("N-", [1, 2]), "N-003");

    // INBOX side of the shared mint: ranks come from `N-NNN` key lines.
    // Ranks are only recognised inside a *header pair* — the key line
    // must be directly followed by a real ISO-8601 timestamp line (the
    // entry-boundary rule), so a bare line reading `ts` is body text,
    // not a timestamp, and a lone `N-##` key line is just body detail.
    assert_eq!(next_entry_key(""), "N-001");
    assert_eq!(next_entry_key("N-001\n2026-12-19T00:00:00Z\nbody\n\n"), "N-002");
    assert_eq!(
        next_entry_key(
            "N-001\n2026-12-19T00:00:00Z\nN-005 not-a-timestamp\nN-005\nb\n\n"
        ),
        "N-002",
        "a body line that merely looks like `N-005` but is not followed by a real ISO-8601 line is body text, not a header, and must not inflate the mint"
    );
    assert_eq!(
        next_entry_key(
            "N-001\n2026-12-19T00:00:00Z\na\n\nN-005\n2026-12-19T06:00:00Z\nb\n\n"
        ),
        "N-006",
        "INBOX key mint is max+1 over real header pairs via the same helper as next_q_id"
    );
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
    // Cycle label is zero-padded to width 3, matching every other
    // cycle-label formatter in the crate — never the un-padded `cycle-2`.
    assert!(raw.contains("*asked: cycle-002*"), "cycle label must be zero-padded; got: {raw:?}");
    assert!(!raw.contains("*asked: cycle-2*"), "un-padded cycle label must not appear; got: {raw:?}");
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

// --- serialize_section: does not inject an absent *priority:* line ----------

#[test]
fn serialize_section_does_not_inject_absent_priority_line() {
    // A legacy question authored before the `*priority:*` field
    // existed: no line in the file, `priority_present == false`.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 legacy question?\n*answer:*\n\n");

    let qs_before = parse_questions(&path).unwrap();
    assert!(
        !qs_before[0].priority_present,
        "no `*priority:*` line in the fixture: priority_present must be false"
    );
    assert_eq!(
        qs_before[0].priority,
        QuestionPriority::Hard,
        "semantic default is still Hard even though the line is absent"
    );

    // Any mutation that goes through serialize_section (Answer here)
    // must NOT materialize a `*priority:*` line that was never there.
    apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "float32".to_owned() },
        CTX,
    )
    .unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        !raw.contains("*priority:"),
        "serialize_section must not inject an unauthored *priority:* line: {raw}"
    );

    let qs_after = parse_questions(&path).unwrap();
    assert!(!qs_after[0].priority_present);
    assert_eq!(qs_after[0].priority, QuestionPriority::Hard);
}

#[test]
fn serialize_section_keeps_priority_line_when_it_was_present() {
    // Companion to the test above: a question that DOES carry an
    // explicit `*priority:*` line (soft, in this case, so it can't be
    // confused with the semantic default) must keep it after a
    // mutation round-trips through serialize_section.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 explicit soft?\n*priority: soft*\n*answer:*\n\n");

    let qs_before = parse_questions(&path).unwrap();
    assert!(qs_before[0].priority_present);
    assert_eq!(qs_before[0].priority, QuestionPriority::Soft);

    apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "float32".to_owned() },
        CTX,
    )
    .unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("*priority: soft*"),
        "an explicitly-authored *priority:* line must survive a mutation: {raw}"
    );

    let qs_after = parse_questions(&path).unwrap();
    assert!(qs_after[0].priority_present);
    assert_eq!(qs_after[0].priority, QuestionPriority::Soft);

    // And an explicit Revise{priority: Some(_)} on a question that
    // never had the line must cause it to be written from here on.
    let dir2 = tempdir().unwrap();
    let path2 = dir2.path().join("QUESTIONS.md");
    write_questions(&path2, "## Q-001 legacy, then revised?\n*answer:*\n\n");
    apply_mutation(
        &path2,
        "Q-001",
        Mutation::Revise { prompt: None, priority: Some(QuestionPriority::Soft) },
        CTX,
    )
    .unwrap();
    let raw2 = fs::read_to_string(&path2).unwrap();
    assert!(
        raw2.contains("*priority: soft*"),
        "an explicit Revise{{priority}} must write the line even on a legacy question: {raw2}"
    );
}

// --- parse_questions_from_str ----------------------------------------------

#[test]
fn questions_parser_from_str_parses_in_memory() {
    let raw = "## Q-001 inline?\n*answer:* sure\n";
    let qs = parse_questions_from_str(Path::new("<mem>"), raw).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].id, "Q-001");
    assert_eq!(qs[0].answer.as_deref(), Some("sure"));
}

// --- apply_mutation: fixed today string for determinism ---------------------

/// Fixed date string used in all `apply_mutation` tests for
/// deterministic signature assertions.
const TODAY: &str = "2026-06-04";

/// Fixed `MutationContext` with no prior cycle, for tests that don't
/// care about the cycle-aware auto-fill wording.
const CTX: MutationContext<'static> = MutationContext {
    today: TODAY,
    cycle: None,
};

fn write_questions(path: &std::path::Path, body: &str) {
    fs::write(path, format!("# Questions\n\n{body}")).unwrap();
}

// --- apply_mutation: Answer — fill open --------------------------------------

#[test]
fn apply_mutation_answer_fills_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 dtype budget?\n*asked: cycle-001*\n*answer:*\n\n");

    let outcome = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "use float32 everywhere".to_owned() },
        CTX,
    )
    .unwrap();
    assert_eq!(outcome.id, "Q-001");
    assert_eq!(outcome.from, QuestionStatus::Open);
    assert_eq!(outcome.to, QuestionStatus::Answered);

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1);
    assert!(!qs[0].is_open(), "question must now be answered");
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("use float32 everywhere"), "answer text missing: {ans}");
    assert!(ans.contains("\u{2014} PI, 2026-06-04"), "PI signature missing: {ans}");
}

// --- apply_mutation: Answer — refuse already-answered without mode ----------

#[test]
fn apply_mutation_answer_refuses_when_already_answered() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 dtype budget?\n*answer:* float32 \u{2014} PI, 2026-05-01\n\n");

    let err = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "new answer".to_owned() },
        CTX,
    )
    .unwrap_err();
    assert!(
        matches!(err, QuestionsError::AlreadyAnswered { .. }),
        "expected AlreadyAnswered, got: {err:?}",
    );
}

// --- apply_mutation: Answer — overwrite replaces existing answer ------------

#[test]
fn apply_mutation_answer_overwrite_replaces() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 dtype budget?\n*answer:* float32 \u{2014} PI, 2026-05-01\n\n");

    let outcome = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::Overwrite, text: "revised: bfloat16".to_owned() },
        CTX,
    )
    .unwrap();
    assert_eq!(outcome.from, QuestionStatus::Answered);
    assert_eq!(outcome.to, QuestionStatus::Answered);

    let qs = parse_questions(&path).unwrap();
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("revised: bfloat16"), "new answer missing: {ans}");
    assert!(ans.contains("\u{2014} PI, 2026-06-04"), "new signature missing: {ans}");
    assert!(!ans.contains("float32"), "old answer must be replaced: {ans}");
}

// --- apply_mutation: Answer — append concatenates and round-trips -----------

#[test]
fn apply_mutation_answer_append_concatenates_and_reparses() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 dtype budget?\n*answer:* float32 \u{2014} PI, 2026-05-01\n\n");

    apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::Append, text: "update: also check bfloat16".to_owned() },
        CTX,
    )
    .unwrap();

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 1, "still one question after append");
    let ans = qs[0].answer.as_deref().unwrap();
    assert!(ans.contains("float32"), "original line must remain: {ans}");
    assert!(ans.contains("update: also check bfloat16"), "appended line missing: {ans}");
    assert!(ans.contains("\u{2014} PI, 2026-06-04"), "appended signature missing: {ans}");
}

// --- apply_mutation: unknown id errors ---------------------------------------

#[test]
fn apply_mutation_unknown_id_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 dtype budget?\n*answer:*\n\n");

    let err = apply_mutation(
        &path,
        "Q-099",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "nope".to_owned() },
        CTX,
    )
    .unwrap_err();
    assert!(
        matches!(err, QuestionsError::QuestionNotFound { .. }),
        "expected QuestionNotFound, got: {err:?}",
    );
}

// --- apply_mutation: stamps PI signature -------------------------------------

#[test]
fn apply_mutation_answer_stamps_pi_signature() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 what dtype?\n*answer:*\n\n");

    apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "float32".to_owned() },
        CTX,
    )
    .unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("float32 \u{2014} PI, 2026-06-04"),
        "em-dash signature not found in: {raw}",
    );
}

// --- apply_mutation: exact-match-only id resolution (Q-1 -> Q-001, no globs) -

#[test]
fn apply_mutation_canonicalizes_unpadded_id_exact_match_only() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 first?\n*answer:*\n\n## Q-010 tenth?\n*answer:*\n\n",
    );

    // `Q-1` canonicalizes to `Q-001` and finds it exactly — it must NOT
    // glob-match `Q-010` or any other id sharing a prefix/substring.
    let outcome = apply_mutation(
        &path,
        "Q-1",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "a".to_owned() },
        CTX,
    )
    .unwrap();
    assert_eq!(outcome.id, "Q-001");

    let qs = parse_questions(&path).unwrap();
    let q10 = qs.iter().find(|q| q.id == "Q-010").unwrap();
    assert!(q10.is_open(), "Q-010 must be untouched by a Q-1 mutation");

    // A truly unknown id (non-numeric suffix, so it canonicalizes to
    // itself rather than any rank) is refused, not silently coerced
    // into a prefix/substring match against `Q-010`.
    let err = apply_mutation(
        &path,
        "Q-01x",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "b".to_owned() },
        CTX,
    )
    .unwrap_err();
    assert!(
        matches!(err, QuestionsError::QuestionNotFound { .. }),
        "Q-01x must not glob-match Q-010, got: {err:?}",
    );
}

// --- QuestionStatus precedence: dismissed > answered > open ------------------

#[test]
fn question_status_precedence_dismissed_over_answered_over_open() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "\
## Q-001 open?\n*answer:*\n\n\
## Q-002 answered?\n*answer:* yes\n\n\
## Q-003 dismissed but unanswered?\n*dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n\
## Q-004 dismissed and answered?\n*dismissed: moot \u{2014} agent, 2026-06-01*\n*answer:* yes\n\n",
    );
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs[0].status(), QuestionStatus::Open);
    assert_eq!(qs[1].status(), QuestionStatus::Answered);
    assert_eq!(qs[2].status(), QuestionStatus::Dismissed, "dismissed beats open");
    assert_eq!(qs[3].status(), QuestionStatus::Dismissed, "dismissed beats answered");
    assert!(!qs[2].is_open() && !qs[3].is_open(), "dismissed is never open");
}

// --- Dismissal tombstone parsing + backward compatibility --------------------

#[test]
fn dismissed_tombstone_parses_reason_actor_and_date() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 still relevant?\n*dismissed: superseded by Q-010 \u{2014} PI, 2026-06-01*\n*answer:*\n\n",
    );
    let qs = parse_questions(&path).unwrap();
    let d = qs[0].dismissed.as_ref().expect("dismissal must parse");
    assert_eq!(d.actor, Some(DismissActor::Pi));
    assert_eq!(d.body, "superseded by Q-010");
    assert_eq!(d.date.as_deref(), Some("2026-06-01"));
}

#[test]
fn dismissed_tombstone_lenient_fallback_never_promotes_to_pi() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    // Malformed signature suffix (no comma before the date) — the
    // LENIENT fallback must record `actor: None`, never `Pi`.
    write_questions(
        &path,
        "## Q-001 malformed?\n*dismissed: no signature here*\n*answer:*\n\n",
    );
    let qs = parse_questions(&path).unwrap();
    let d = qs[0].dismissed.as_ref().expect("dismissal must still be recognised");
    assert_ne!(d.actor, Some(DismissActor::Pi), "must never promote an unparsed suffix to PI");
    assert_eq!(d.actor, None);
    assert_eq!(qs[0].status(), QuestionStatus::Dismissed, "tombstone alone is enough");
}

#[test]
fn missing_dismissed_line_is_backward_compatible() {
    // A file with no `*dismissed:*` line at all — the exact shape of
    // every `QUESTIONS.md` authored before this leaf — must parse
    // byte-identically to the pre-leaf fields, with `dismissed: None`.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    let raw = "# Questions\n\n\
## Q-001 disulfide pattern matches knot?\n\
*asked: cycle-002*\n\
*answer:*\n\
\n\
## Q-002 binding-assay concentration range?\n\
*asked: cycle-003*\n\
*answer:* 1 nM to 10 \u{b5}M, log-spaced. \u{2014} PI, 2026-05-04\n";
    fs::write(&path, raw).unwrap();
    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs.len(), 2);
    assert_eq!(qs[0].dismissed, None);
    assert_eq!(qs[1].dismissed, None);
    assert_eq!(qs[0].prompt, "disulfide pattern matches knot?");
    assert_eq!(qs[0].status(), QuestionStatus::Open);
    assert_eq!(qs[1].status(), QuestionStatus::Answered);
}

// --- Strike stripping: tombstone-gated, inner `~~` round-trips ---------------

#[test]
fn strike_stripped_when_dismissed_inner_tilde_round_trips() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 is ~~this~~ still open?\n*answer:*\n\n");

    apply_mutation(
        &path,
        "Q-001",
        Mutation::Dismiss { reason: Some("moot".to_owned()), actor: DismissActor::Pi },
        CTX,
    )
    .unwrap();

    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("## Q-001 ~~is ~~this~~ still open?~~"),
        "H2 must be wrapped in an OUTER ~~…~~ while the inner ~~this~~ survives untouched: {raw}",
    );

    let qs = parse_questions(&path).unwrap();
    assert_eq!(
        qs[0].prompt, "is ~~this~~ still open?",
        "outer wrap stripped, inner ~~ round-trips exactly"
    );
    assert_eq!(qs[0].status(), QuestionStatus::Dismissed);
}

#[test]
fn mismatched_strike_without_tombstone_is_flagged_not_eaten() {
    // A prompt that legitimately starts and ends with `~~` but has NO
    // dismissal tombstone must NOT be silently stripped — the tildes
    // stay in the prompt text as a visible mismatch instead.
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 ~~is this struck?~~\n*answer:*\n\n");

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs[0].dismissed, None);
    assert_eq!(
        qs[0].prompt, "~~is this struck?~~",
        "no tombstone => strike must NOT be silently eaten"
    );
}

// --- apply_mutation: Clear removes dismissal before answer -------------------

#[test]
fn apply_mutation_clear_removes_dismissal_first_when_both_present() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 both layers?\n*dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:* float32 \u{2014} PI, 2026-05-01\n\n",
    );

    let outcome = apply_mutation(&path, "Q-001", Mutation::Clear, CTX).unwrap();
    assert_eq!(outcome.from, QuestionStatus::Dismissed);
    assert_eq!(
        outcome.to,
        QuestionStatus::Answered,
        "clearing the dismissal must reveal the answer underneath, not destroy it too"
    );

    let qs = parse_questions(&path).unwrap();
    assert_eq!(qs[0].dismissed, None, "dismissal removed");
    assert_eq!(qs[0].answer.as_deref(), Some("float32 \u{2014} PI, 2026-05-01"), "answer untouched");
}

// --- apply_mutation: FillOpen succeeds on dismissed-but-unanswered -----------

#[test]
fn apply_mutation_fillopen_succeeds_on_dismissed_but_unanswered() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 dismissed but unanswered?\n*dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n",
    );

    // `is_open()` is false here (dismissed beats open), but the gate is
    // `answer.is_some()`, not `is_open()` — FillOpen must still succeed.
    let qs_before = parse_questions(&path).unwrap();
    assert!(!qs_before[0].is_open());
    assert!(qs_before[0].answer.is_none());

    let outcome = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::FillOpen, text: "float32".to_owned() },
        CTX,
    )
    .unwrap();
    assert_eq!(outcome.from, QuestionStatus::Dismissed);
    assert_eq!(outcome.to, QuestionStatus::Dismissed, "dismissed still outranks the new answer");

    let qs = parse_questions(&path).unwrap();
    assert!(qs[0].answer.as_deref().unwrap().contains("float32"));
    assert!(qs[0].dismissed.is_some(), "dismissal is untouched by answering underneath it");
}

// --- apply_mutation: error paths ---------------------------------------------

#[test]
fn apply_mutation_already_dismissed_error() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n");

    let err = apply_mutation(
        &path,
        "Q-001",
        Mutation::Dismiss { reason: Some("again".to_owned()), actor: DismissActor::Agent },
        CTX,
    )
    .unwrap_err();
    assert!(matches!(err, QuestionsError::AlreadyDismissed { .. }), "got: {err:?}");
}

#[test]
fn apply_mutation_not_open_error_on_revise_after_answer() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:* yes\n\n");

    let err = apply_mutation(
        &path,
        "Q-001",
        Mutation::Revise { prompt: Some("y?".to_owned()), priority: None },
        CTX,
    )
    .unwrap_err();
    assert!(
        matches!(err, QuestionsError::NotOpen { current: QuestionStatus::Answered, .. }),
        "got: {err:?}",
    );
}

#[test]
fn apply_mutation_nothing_to_clear_error() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");

    let err = apply_mutation(&path, "Q-001", Mutation::Clear, CTX).unwrap_err();
    assert!(matches!(err, QuestionsError::NothingToClear { .. }), "got: {err:?}");
}

// --- apply_mutation: empty-reason auto-fill wording, both actors ------------

#[test]
fn apply_mutation_dismiss_empty_reason_autofills_pi_wording() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");
    let ctx = MutationContext { today: TODAY, cycle: Some(7) };

    apply_mutation(
        &path,
        "Q-001",
        Mutation::Dismiss { reason: None, actor: DismissActor::Pi },
        ctx,
    )
    .unwrap();

    let qs = parse_questions(&path).unwrap();
    let body = &qs[0].dismissed.as_ref().unwrap().body;
    assert!(body.contains("dismissed by the PI"), "got: {body}");
    assert!(body.contains(TODAY), "got: {body}");
    assert!(body.contains("cycle-007"), "got: {body}");
}

#[test]
fn apply_mutation_dismiss_whitespace_only_reason_autofills_agent_wording() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");
    let ctx = MutationContext { today: TODAY, cycle: Some(3) };

    apply_mutation(
        &path,
        "Q-001",
        // Whitespace-only reason must be treated the same as absent.
        Mutation::Dismiss { reason: Some("   ".to_owned()), actor: DismissActor::Agent },
        ctx,
    )
    .unwrap();

    let qs = parse_questions(&path).unwrap();
    let body = &qs[0].dismissed.as_ref().unwrap().body;
    assert!(body.contains("withdrawn by the agent"), "got: {body}");
    assert!(body.contains("cycle-003"), "got: {body}");
}

// --- apply_mutation: ONE table-driven test over every Mutation x from-state --

/// Error-shape predicate for a table row, avoided as a `PartialEq` on
/// `QuestionsError` (not derived) by matching on the variant instead.
type ErrPredicate = fn(&QuestionsError) -> bool;

fn is_already_answered(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::AlreadyAnswered { .. })
}
fn is_already_dismissed(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::AlreadyDismissed { .. })
}
fn is_not_open(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::NotOpen { .. })
}
fn is_nothing_to_clear(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::NothingToClear { .. })
}
fn is_nothing_to_replace(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::NothingToReplace { .. })
}
fn is_nothing_to_append(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::NothingToAppend { .. })
}
fn is_no_change_requested(e: &QuestionsError) -> bool {
    matches!(e, QuestionsError::NoChangeRequested { .. })
}

enum Expect {
    Transition(QuestionStatus, QuestionStatus),
    Error(ErrPredicate),
}

/// Seed markdown for each of the three starting states, all under the
/// same id `Q-001` so every row can target `"Q-001"` uniformly.
fn seed_for(state: QuestionStatus) -> &'static str {
    match state {
        QuestionStatus::Open => "## Q-001 x?\n*answer:*\n\n",
        QuestionStatus::Answered => "## Q-001 x?\n*answer:* prior \u{2014} PI, 2026-05-01\n\n",
        QuestionStatus::Dismissed => {
            "## Q-001 x?\n*dismissed: moot \u{2014} PI, 2026-05-01*\n*answer:*\n\n"
        }
    }
}

#[test]
fn apply_mutation_table_driven_every_mutation_x_from_state() {
    let rows: Vec<(&str, QuestionStatus, Mutation, Expect)> = vec![
        (
            "Open + Answer(FillOpen) -> Answered",
            QuestionStatus::Open,
            Mutation::Answer { mode: AnswerMode::FillOpen, text: "a".to_owned() },
            Expect::Transition(QuestionStatus::Open, QuestionStatus::Answered),
        ),
        (
            // Was `-> Answered` (a silent-fill bug: --replace on a
            // fully-open question used to act as a plain fill). Fixed
            // in the v0.8.1 mutation-preconditions leaf: Overwrite is a
            // target-state precondition, not just a FillOpen guard.
            "Open + Answer(Overwrite) -> NothingToReplace",
            QuestionStatus::Open,
            Mutation::Answer { mode: AnswerMode::Overwrite, text: "a".to_owned() },
            Expect::Error(is_nothing_to_replace),
        ),
        (
            // Was `-> Answered` (the same silent-fill bug for --add).
            "Open + Answer(Append) -> NothingToAppend",
            QuestionStatus::Open,
            Mutation::Answer { mode: AnswerMode::Append, text: "a".to_owned() },
            Expect::Error(is_nothing_to_append),
        ),
        (
            "Answered + Answer(FillOpen) -> AlreadyAnswered",
            QuestionStatus::Answered,
            Mutation::Answer { mode: AnswerMode::FillOpen, text: "a".to_owned() },
            Expect::Error(is_already_answered),
        ),
        (
            "Answered + Answer(Overwrite) -> Answered",
            QuestionStatus::Answered,
            Mutation::Answer { mode: AnswerMode::Overwrite, text: "a".to_owned() },
            Expect::Transition(QuestionStatus::Answered, QuestionStatus::Answered),
        ),
        (
            "Answered + Answer(Append) -> Answered",
            QuestionStatus::Answered,
            Mutation::Answer { mode: AnswerMode::Append, text: "a".to_owned() },
            Expect::Transition(QuestionStatus::Answered, QuestionStatus::Answered),
        ),
        (
            "Dismissed + Answer(FillOpen) -> stays Dismissed",
            QuestionStatus::Dismissed,
            Mutation::Answer { mode: AnswerMode::FillOpen, text: "a".to_owned() },
            Expect::Transition(QuestionStatus::Dismissed, QuestionStatus::Dismissed),
        ),
        (
            "Open + Revise -> Open (no status change)",
            QuestionStatus::Open,
            Mutation::Revise { prompt: Some("y?".to_owned()), priority: None },
            Expect::Transition(QuestionStatus::Open, QuestionStatus::Open),
        ),
        (
            "Answered + Revise -> NotOpen",
            QuestionStatus::Answered,
            Mutation::Revise { prompt: Some("y?".to_owned()), priority: None },
            Expect::Error(is_not_open),
        ),
        (
            "Dismissed + Revise -> NotOpen",
            QuestionStatus::Dismissed,
            Mutation::Revise { prompt: Some("y?".to_owned()), priority: None },
            Expect::Error(is_not_open),
        ),
        (
            "Open + Revise(no prompt, no priority) -> NoChangeRequested",
            QuestionStatus::Open,
            Mutation::Revise { prompt: None, priority: None },
            Expect::Error(is_no_change_requested),
        ),
        (
            // Precedence: a dismissed question with neither field given
            // must refuse as NotOpen, NOT NoChangeRequested — NotOpen
            // names the real blocker (the question is settled); a
            // "no change requested" refusal would send the caller down
            // a dead end (adding text would still be refused).
            "Dismissed + Revise(no prompt, no priority) -> NotOpen (precedence over NoChangeRequested)",
            QuestionStatus::Dismissed,
            Mutation::Revise { prompt: None, priority: None },
            Expect::Error(is_not_open),
        ),
        (
            "Open + Dismiss(Pi) -> Dismissed",
            QuestionStatus::Open,
            Mutation::Dismiss { reason: Some("r".to_owned()), actor: DismissActor::Pi },
            Expect::Transition(QuestionStatus::Open, QuestionStatus::Dismissed),
        ),
        (
            "Answered + Dismiss(Agent) -> Dismissed",
            QuestionStatus::Answered,
            Mutation::Dismiss { reason: Some("r".to_owned()), actor: DismissActor::Agent },
            Expect::Transition(QuestionStatus::Answered, QuestionStatus::Dismissed),
        ),
        (
            "Dismissed + Dismiss -> AlreadyDismissed",
            QuestionStatus::Dismissed,
            Mutation::Dismiss { reason: Some("r".to_owned()), actor: DismissActor::Pi },
            Expect::Error(is_already_dismissed),
        ),
        (
            "Open + Clear -> NothingToClear",
            QuestionStatus::Open,
            Mutation::Clear,
            Expect::Error(is_nothing_to_clear),
        ),
        (
            "Answered + Clear -> Open",
            QuestionStatus::Answered,
            Mutation::Clear,
            Expect::Transition(QuestionStatus::Answered, QuestionStatus::Open),
        ),
        (
            "Dismissed(unanswered) + Clear -> Open",
            QuestionStatus::Dismissed,
            Mutation::Clear,
            Expect::Transition(QuestionStatus::Dismissed, QuestionStatus::Open),
        ),
    ];

    for (label, from_state, mutation, expect) in rows {
        let dir = tempdir().unwrap();
        let path = dir.path().join("QUESTIONS.md");
        write_questions(&path, seed_for(from_state));

        let result = apply_mutation(&path, "Q-001", mutation, CTX);
        match expect {
            Expect::Transition(want_from, want_to) => {
                let outcome = result.unwrap_or_else(|e| panic!("[{label}] expected Ok, got Err: {e:?}"));
                assert_eq!(outcome.from, want_from, "[{label}] wrong `from`");
                assert_eq!(outcome.to, want_to, "[{label}] wrong `to`");
            }
            Expect::Error(pred) => {
                let err = result.err().unwrap_or_else(|| panic!("[{label}] expected Err, got Ok"));
                assert!(pred(&err), "[{label}] wrong error variant: {err:?}");
            }
        }
    }
}

// --- apply_mutation: Clear reveals a hidden answer only when one exists -----

#[test]
fn apply_mutation_clear_dismissed_and_answered_names_revealed_answer_in_detail() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 x?\n*dismissed: moot \u{2014} PI, 2026-05-01*\n*answer:* float32 \u{2014} PI, 2026-05-01\n\n",
    );

    let outcome = apply_mutation(&path, "Q-001", Mutation::Clear, CTX).unwrap();
    assert_eq!(outcome.from, QuestionStatus::Dismissed);
    assert_eq!(outcome.to, QuestionStatus::Answered);
    assert!(
        outcome.detail.contains("revealed existing answer: float32"),
        "detail must name the answer the dismissal was hiding: {}",
        outcome.detail,
    );
    // Semicolon, not em-dash: the summary line already renders
    // `<from -> to> — <detail>`, so an em-dash inside `detail` would
    // collide with it.
    assert!(
        outcome.detail.contains("cleared dismissal; revealed"),
        "must be semicolon-separated, not em-dash-separated: {}",
        outcome.detail,
    );
}

#[test]
fn apply_mutation_clear_dismissed_and_unanswered_detail_omits_revealed_wording() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(
        &path,
        "## Q-001 x?\n*dismissed: moot \u{2014} PI, 2026-05-01*\n*answer:*\n\n",
    );

    let outcome = apply_mutation(&path, "Q-001", Mutation::Clear, CTX).unwrap();
    assert_eq!(outcome.from, QuestionStatus::Dismissed);
    assert_eq!(outcome.to, QuestionStatus::Open);
    assert_eq!(
        outcome.detail, "cleared dismissal",
        "an unanswered dismissal must not claim to reveal anything",
    );
    assert!(!outcome.detail.contains("revealed"));
}

// --- apply_mutation: refusal message content --------------------------------

#[test]
fn apply_mutation_nothing_to_replace_message_names_the_flag() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");

    let err = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::Overwrite, text: "a".to_owned() },
        CTX,
    )
    .unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("nothing to replace"), "got: {msg}");
    assert!(msg.contains("--replace"), "got: {msg}");
}

#[test]
fn apply_mutation_nothing_to_append_message_names_the_flag() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");

    let err = apply_mutation(
        &path,
        "Q-001",
        Mutation::Answer { mode: AnswerMode::Append, text: "a".to_owned() },
        CTX,
    )
    .unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("nothing to add to"), "got: {msg}");
    assert!(msg.contains("--add"), "got: {msg}");
}

#[test]
fn apply_mutation_no_change_requested_message_content() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("QUESTIONS.md");
    write_questions(&path, "## Q-001 x?\n*answer:*\n\n");

    let err = apply_mutation(&path, "Q-001", Mutation::Revise { prompt: None, priority: None }, CTX)
        .unwrap_err();
    assert!(err.to_string().contains("no change"), "got: {err}");
}

// --- parse_questions_from_str ------------------------------------------------

#[test]
fn questions_parser_from_str_parses_in_memory_dismissed_none_by_default() {
    let raw = "## Q-001 inline?\n*answer:* sure\n";
    let qs = parse_questions_from_str(Path::new("<mem>"), raw).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].id, "Q-001");
    assert_eq!(qs[0].answer.as_deref(), Some("sure"));
    assert_eq!(qs[0].dismissed, None);
}
