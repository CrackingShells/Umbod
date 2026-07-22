//! Integration tests for `umbod questions [--all | --topic X] [--open
//! | --answered] [--id Q-NNN --answer TEXT [--overwrite | --append]]`.
//!
//! Tests cover:
//! - default filter (no flags) lists open questions across topics;
//! - `--answered` filter keeps only answered questions;
//! - `--topic X` restricts the listing to one topic;
//! - JSON mode emits the expected schema with `status` field;
//! - empty match yields a banner row;
//! - no questions in any topic yields the banner too;
//! - fill-open: writes the answer block and stamps the PI signature;
//! - refuse-when-answered: Refused (E_REFUSED) without mode flag;
//! - --overwrite replaces an existing answer;
//! - --append adds a signed line below the existing body;
//! - off-main branch → Refused (E_REFUSED);
//! - unknown id → NotFound (E_NOTFOUND);
//! - malformed QUESTIONS.md → SchemaInvalid (E_SCHEMA);
//! - --overwrite + --append clap conflict → caught at CLI level.

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::shared::questions::run_questions_to;
use umbod::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
use umbod::ux::color::ColorConfig;
use umbod::ux::error::UmbodError;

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

fn default_status(slug: &str, state: TopicState) -> StatusFrontmatter {
    StatusFrontmatter {
        topic: slug.to_owned(),
        state,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    }
}

/// Lay out a synthetic topic with a custom QUESTIONS.md body.
fn make_topic_with_questions(root: &Path, slug: &str, state: TopicState, questions_md: &str) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(&default_status(slug, state)).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), questions_md).unwrap();
}

#[allow(clippy::too_many_arguments)]
fn run_to_string(
    root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    json_mode: bool,
    // Inert scaffolding arg: this read helper always disables colour for
    // stable, escape-free assertions regardless of what callers pass.
    _no_color: bool,
) -> String {
    run_to_string_full(root, all, topic_filter, open, answered, false, json_mode)
}

/// Same as [`run_to_string`] but exposes `--full` for the cards-view tests.
#[allow(clippy::too_many_arguments)]
fn run_to_string_full(
    root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    full: bool,
    json_mode: bool,
) -> String {
    let mode = if json_mode {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(
        root,
        all,
        topic_filter,
        open,
        answered,
        full,
        None,   // id
        None,   // answer (read mode)
        false,  // overwrite
        false,  // append
        mode,
        &color,
        &mut buf,
    )
    .expect("questions must succeed");
    String::from_utf8(buf).expect("utf-8 output")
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

#[test]
fn cmd_questions_default_lists_open_across_topics() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let out = run_to_string(dir.path(), false, None, false, false, false, true);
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
fn cmd_questions_answered_filter_hides_open() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string(dir.path(), false, None, false, true, false, true);
    // Only Q-002 (answered) should show.
    assert!(out.contains("batch size?"), "answered Q must show: {out}");
    assert!(!out.contains("dtype budget?"), "open Q must be hidden: {out}");
}

#[test]
fn cmd_questions_topic_filter_restricts_listing() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let out = run_to_string(dir.path(), false, Some("alpha"), false, false, false, true);
    assert!(out.contains("alpha"), "alpha must show");
    assert!(!out.contains("beta"), "beta must not show: {out}");
    assert!(!out.contains("cell line?"), "beta question must not show: {out}");
}

#[test]
fn cmd_questions_unknown_topic_yields_empty_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string(dir.path(), false, Some("ghost"), false, false, false, true);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

#[test]
fn cmd_questions_empty_questions_files_yields_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_NONE);
    make_topic_with_questions(dir.path(), "beta", TopicState::Active, Q_NONE);

    let out = run_to_string(dir.path(), true, None, false, false, false, true);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

#[test]
fn cmd_questions_json_emits_array_with_status_field() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    // Use --open flag to trigger table mode; open-only filter → one row.
    let out = run_to_string(dir.path(), false, None, true, false, true, true);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let arr = v.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1, "expected one open question row");
    let row = &arr[0];
    assert_eq!(row["topic"].as_str(), Some("alpha"));
    assert_eq!(row["id"].as_str(), Some("Q-001"));
    assert_eq!(row["status"].as_str(), Some("open"));
    assert_eq!(row["asked_cycle"].as_u64(), Some(1));
    assert!(row["answer"].is_null(), "open question answer is null: {row}");
}

#[test]
fn cmd_questions_json_answered_filter_includes_answer_text() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string(dir.path(), false, None, false, true, true, true);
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
fn cmd_questions_human_table_includes_header_columns() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    // Use --open flag to trigger table mode; renders a fixed-width table.
    let out = run_to_string(dir.path(), false, None, true, false, false, true);
    // Header row.
    assert!(out.contains("topic"));
    assert!(out.contains("id"));
    assert!(out.contains("prompt"));
    assert!(out.contains("asked"));
    assert!(out.contains("answer"));
    // Footer count.
    assert!(out.contains("(1 question)"), "footer count missing: {out}");
}

#[test]
fn questions_digest_when_no_filter() {
    // Bare `umbod questions` (no flags) renders the digest — per-topic
    // grouping with next_decision and open-only questions. This covers
    // the relocated `asks` behaviour.
    //
    // `Q_OPEN_ALPHA`'s Q-001 carries no explicit `*priority:*` line, so
    // it parses as `hard` (the legacy-question default) and is open —
    // meaning the persisted `active` state must render as the *derived*
    // `blocked` overlay here (see `derive_display_state` in
    // `commands/shared/questions.rs`, and the sibling
    // `questions_digest_active_with_no_open_hard_questions_stays_active`
    // / `questions_table_topic_state_derives_blocked_for_open_hard_question`
    // tests below), not the raw persisted state.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_handoff(dir.path(), "alpha", 1, "open", "address dtype budget");

    // JSON digest mode: array of per-topic objects.
    let out = run_to_string(dir.path(), false, None, false, false, true, true);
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
    // Only open question Q-001 should appear in the digest.
    let qs = row["open_questions"].as_array().unwrap();
    assert_eq!(qs.len(), 1, "only open questions in digest");
    assert_eq!(qs[0]["id"].as_str(), Some("Q-001"));
    assert!(row["stall_message"].is_null());
}

#[test]
fn questions_digest_active_with_no_open_hard_questions_stays_active() {
    // Sibling of `questions_digest_when_no_filter`: an `active` topic
    // whose only open question is `soft` (or fully answered) must NOT be
    // overlaid as blocked — the derivation is hard-question-specific.
    let dir = tempdir().unwrap();
    const Q_SOFT_ONLY: &str = "\
# Questions

## Q-001 nice-to-know?
*asked: cycle-001*
*priority: soft*
*answer:*
";
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_SOFT_ONLY);

    let out = run_to_string(dir.path(), false, None, false, false, true, true);
    let v: Value = serde_json::from_str(&out).expect("json parse");
    let row = &v.as_array().unwrap()[0];
    assert_eq!(
        row["state"].as_str(),
        Some("active"),
        "a soft-only open question must not derive a blocked state; got: {row}",
    );
}

#[test]
fn questions_table_topic_state_derives_blocked_for_open_hard_question() {
    // Sibling of `questions_digest_when_no_filter` for the flat
    // `TableRowView.topic_state` field: `--topic` (any read filter)
    // renders the table, and the JSON `topic_state` must carry the same
    // derived-blocked overlay as the digest's `state` field.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string(dir.path(), false, Some("alpha"), true, false, true, true);
    let v: Value = serde_json::from_str(&out).expect("json parse");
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
    // `umbod questions --topic alpha` (any filter flag) renders the flat
    // table rather than the digest.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    // Human table mode with a topic filter.
    let out = run_to_string(dir.path(), false, Some("alpha"), false, false, false, true);
    // Table header columns present.
    assert!(out.contains("topic"), "header topic column: {out}");
    assert!(out.contains("id"), "header id column: {out}");
    assert!(out.contains("prompt"), "header prompt column: {out}");
    // Only alpha data, not beta.
    assert!(out.contains("dtype budget?"), "alpha Q-001 prompt: {out}");
    assert!(!out.contains("cell line?"), "beta must be filtered: {out}");
    // Footer present.
    assert!(out.contains("question"), "footer missing: {out}");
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
    let out = run_to_string_full(dir.path(), false, Some("alpha"), false, false, true, false);
    std::env::remove_var("COLUMNS");

    assert!(out.contains("Q-001"), "question id must appear: {out}");
    for word in LONG_PROMPT.split_whitespace() {
        assert!(out.contains(word), "word `{word}` missing: {out}");
    }
    assert!(out.contains("▏"), "gutter glyph must appear in cards view: {out}");
    // Must NOT look like the flat table: no wide header row of bare
    // column names glued together the table way, and no giant run of
    // spaces the fixed-width table pads with for a long prompt column.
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
fn cmd_questions_full_empty_result_yields_banner() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let out = run_to_string_full(dir.path(), false, Some("ghost"), false, false, true, false);
    assert!(out.contains("(no questions match"), "expected banner, got: {out}");
}

#[test]
fn cmd_questions_full_json_byte_identical_to_non_full() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);
    make_topic_with_questions(dir.path(), "beta", TopicState::Blocked, Q_OPEN_BETA);

    let without_full = run_to_string_full(dir.path(), false, Some("alpha"), false, false, false, true);
    let with_full = run_to_string_full(dir.path(), false, Some("alpha"), false, false, true, true);
    assert_eq!(
        without_full, with_full,
        "--json output must be byte-identical with and without --full",
    );
}

#[test]
fn cmd_questions_full_json_byte_identical_across_filters() {
    // Cover the compose-with-filters requirement: --full --topic X --json
    // must equal --topic X --json for several filter combinations.
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    for (open, answered) in [(false, false), (true, false), (false, true)] {
        let without_full = run_to_string_full(dir.path(), true, None, open, answered, false, true);
        let with_full = run_to_string_full(dir.path(), true, None, open, answered, true, true);
        assert_eq!(
            without_full, with_full,
            "--json parity broke for (open={open}, answered={answered})",
        );
    }
}

#[test]
fn cmd_questions_full_llm_byte_identical_to_non_full() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    let without_full = run_to_string_llm_full(dir.path(), false, Some("alpha"), true, false, false);
    let with_full = run_to_string_llm_full(dir.path(), false, Some("alpha"), true, false, true);
    assert_eq!(
        without_full, with_full,
        "--format llm output must be byte-identical with and without --full",
    );
}

// ===========================================================================
// --format llm read tests
// ===========================================================================

fn run_to_string_llm(
    root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
) -> String {
    run_to_string_llm_full(root, all, topic_filter, open, answered, false)
}

/// Same as [`run_to_string_llm`] but exposes `--full` for the LLM-parity test.
#[allow(clippy::too_many_arguments)]
fn run_to_string_llm_full(
    root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    full: bool,
) -> String {
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(
        root,
        all,
        topic_filter,
        open,
        answered,
        full,
        None,
        None,
        false,
        false,
        OutputMode::Llm,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("questions llm must succeed");
    String::from_utf8(buf).expect("utf-8 output")
}

#[test]
fn cmd_questions_llm_digest_is_uncoloured() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    // Bare invocation → digest mode.
    let out = run_to_string_llm(dir.path(), false, None, false, false);
    assert!(
        !out.contains('\x1b'),
        "LLM digest must contain no ANSI escapes; got: {out:?}",
    );
    assert!(out.contains("alpha"), "topic slug must appear: {out}");
    assert!(out.contains("dtype budget?"), "open Q must appear: {out}");
    // Answered Q-002 filtered out of the digest.
    assert!(!out.contains("batch size?"), "answered Q must not appear: {out}");
}

#[test]
fn cmd_questions_llm_table_is_uncoloured() {
    let dir = tempdir().unwrap();
    make_topic_with_questions(dir.path(), "alpha", TopicState::Active, Q_OPEN_ALPHA);

    // --open filter → table mode.
    let out = run_to_string_llm(dir.path(), false, None, true, false);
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

    // Digest mode.
    let out = run_to_string_llm(dir.path(), false, None, false, false);
    assert!(
        out.contains("[soft]"),
        "soft question must have [soft] tag in LLM digest; got: {out:?}",
    );
}

// ===========================================================================
// Write-mode integration tests (--answer path)
// ===========================================================================

/// Initialise a fresh git repository with one commit on `main`.
/// Required because `run_questions_to` in write mode calls
/// `assert_head_on_main`.
fn init_repo_on_main(dir: &Path) {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }
    // Rename to main if git defaulted to a different name.
    let repo2 = Repository::open(dir).unwrap();
    let current_name: Option<String> = {
        let head = repo2.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let repo3 = Repository::open(dir).unwrap();
            let mut branch = repo3.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo3.set_head("refs/heads/main").unwrap();
        }
    }
}

/// Lay out a synthetic topic with a custom QUESTIONS.md body and a
/// git repo on main so the write-mode handler's HEAD gate passes.
fn make_topic_with_questions_on_repo(
    root: &Path,
    slug: &str,
    state: TopicState,
    questions_md: &str,
) {
    init_repo_on_main(root);
    make_topic_with_questions(root, slug, state, questions_md);
}

/// Drive `run_questions_to` in write mode and return the result.
fn run_answer(
    root: &Path,
    topic: &str,
    q_id: &str,
    answer_text: &str,
    overwrite: bool,
    append: bool,
) -> anyhow::Result<String> {
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(
        root,
        false,
        Some(topic),
        false,
        false,
        false,
        Some(q_id),
        Some(answer_text),
        overwrite,
        append,
        OutputMode::Human,
        &ColorConfig::disabled(),
        &mut buf,
    )?;
    Ok(String::from_utf8(buf).expect("utf-8"))
}

/// Helper: get the first UmbodError in the anyhow chain, if any.
fn find_umbod_error(err: &anyhow::Error) -> Option<&UmbodError> {
    err.chain().find_map(|e| e.downcast_ref::<UmbodError>())
}

const Q_OPEN_ONLY: &str = "\
# Questions

## Q-001 concentration range?
*asked: cycle-001*
*answer:*

";

const Q_ANSWERED: &str = "\
# Questions

## Q-001 concentration range?
*asked: cycle-001*
*answer:* 1 nM to 10 µM — PI, 2026-05-01

";

const Q_MALFORMED: &str = "\
# Questions

## Q-001 missing answer line?
*asked: cycle-001*

## Q-002 second?
*answer:*
";

#[test]
fn cmd_questions_answer_fill_open_writes_block() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_OPEN_ONLY);

    let out = run_answer(dir.path(), "alpha", "Q-001", "use float32", false, false).unwrap();
    assert!(out.contains("Q-001"), "summary must mention Q-001: {out}");

    // Read back and confirm the answer was written.
    let qs_path = dir.path().join("__threads__/alpha/QUESTIONS.md");
    let raw = fs::read_to_string(&qs_path).unwrap();
    assert!(raw.contains("use float32"), "answer text missing: {raw}");
    assert!(raw.contains("\u{2014} PI,"), "PI signature missing: {raw}");
    // The question must now be answered when re-parsed.
    let qs = umbod::questions::parse_questions(&qs_path).unwrap();
    assert!(!qs[0].is_open(), "question must be answered after write");
}

#[test]
fn cmd_questions_answer_refuse_when_already_answered() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_ANSWERED);

    let err = run_answer(dir.path(), "alpha", "Q-001", "new answer", false, false).unwrap_err();
    let umbod_err = find_umbod_error(&err).expect("UmbodError in chain");
    assert!(
        matches!(umbod_err, UmbodError::Refused(_)),
        "expected E_REFUSED, got: {umbod_err:?}",
    );
}

#[test]
fn cmd_questions_answer_overwrite_replaces() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_ANSWERED);

    run_answer(dir.path(), "alpha", "Q-001", "revised answer", true, false).unwrap();

    let qs_path = dir.path().join("__threads__/alpha/QUESTIONS.md");
    let raw = fs::read_to_string(&qs_path).unwrap();
    assert!(raw.contains("revised answer"), "new answer missing: {raw}");
    assert!(!raw.contains("1 nM to 10 µM"), "old answer must be gone: {raw}");
}

#[test]
fn cmd_questions_answer_append_adds_line() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_ANSWERED);

    run_answer(dir.path(), "alpha", "Q-001", "also check bfloat16", false, true).unwrap();

    let qs_path = dir.path().join("__threads__/alpha/QUESTIONS.md");
    let qs = umbod::questions::parse_questions(&qs_path).unwrap();
    let ans = qs[0].answer.as_deref().unwrap();
    // Both the original and the appended line must be present.
    assert!(ans.contains("1 nM to 10 µM"), "original line must remain: {ans}");
    assert!(ans.contains("also check bfloat16"), "appended line missing: {ans}");
    assert!(ans.contains("\u{2014} PI,"), "signature missing: {ans}");
}

#[test]
fn cmd_questions_answer_off_main_refused() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_OPEN_ONLY);

    // Switch to a topic branch so HEAD is no longer on main.
    let repo = Repository::open(dir.path()).unwrap();
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("topic/alpha", &head_commit, false).unwrap();
    repo.set_head("refs/heads/topic/alpha").unwrap();

    let err = run_answer(dir.path(), "alpha", "Q-001", "some answer", false, false).unwrap_err();
    let umbod_err = find_umbod_error(&err).expect("UmbodError in chain");
    assert!(
        matches!(umbod_err, UmbodError::Refused(_)),
        "expected E_REFUSED for off-main, got: {umbod_err:?}",
    );
}

#[test]
fn cmd_questions_answer_unknown_id_not_found() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_OPEN_ONLY);

    let err = run_answer(dir.path(), "alpha", "Q-099", "nope", false, false).unwrap_err();
    let umbod_err = find_umbod_error(&err).expect("UmbodError in chain");
    assert!(
        matches!(umbod_err, UmbodError::NotFound(_)),
        "expected E_NOTFOUND, got: {umbod_err:?}",
    );
}

#[test]
fn cmd_questions_answer_malformed_file_schema_invalid() {
    let dir = tempdir().unwrap();
    make_topic_with_questions_on_repo(dir.path(), "alpha", TopicState::Active, Q_MALFORMED);

    let err = run_answer(dir.path(), "alpha", "Q-002", "answer", false, false).unwrap_err();
    let umbod_err = find_umbod_error(&err).expect("UmbodError in chain");
    assert!(
        matches!(umbod_err, UmbodError::SchemaInvalid(_)),
        "expected E_SCHEMA, got: {umbod_err:?}",
    );
    // The error message must mention the repair hint.
    let msg = format!("{umbod_err}");
    assert!(
        msg.contains("umbod validate") || msg.contains("umbod repair"),
        "repair hint missing in: {msg}",
    );
}

#[test]
fn cmd_questions_overwrite_append_conflict() {
    // `--overwrite` and `--append` are declared mutually exclusive at the
    // clap layer, so the binary exits 2 (clap's standard usage-error code)
    // and prints a message mentioning both flags — no handler logic runs.
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_umbod"))
        .args([
            "questions",
            "--topic", "x",
            "--id", "Q-001",
            "--answer", "t",
            "--overwrite",
            "--append",
        ])
        .output()
        .expect("failed to spawn umbod binary");

    assert!(
        !status.status.success(),
        "expected non-zero exit for --overwrite + --append conflict, got 0",
    );
    assert_eq!(
        status.status.code(),
        Some(2),
        "expected clap usage-error exit code 2, got: {:?}",
        status.status.code(),
    );
    let stderr = String::from_utf8_lossy(&status.stderr);
    assert!(
        stderr.contains("--overwrite") && stderr.contains("--append"),
        "stderr must mention both conflicting flags: {stderr}",
    );
}
