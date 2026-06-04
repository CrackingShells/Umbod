//! Integration tests for `wkas questions [--all | --topic X] [--open
//! | --answered]`.
//!
//! Tests cover:
//! - default filter (no flags) lists open questions across topics;
//! - `--answered` filter keeps only answered questions;
//! - `--topic X` restricts the listing to one topic;
//! - JSON mode emits the expected schema with `status` field;
//! - empty match yields a banner row;
//! - no questions in any topic yields the banner too.

use std::fs;
use std::path::Path;

use serde_json::Value;
use tempfile::tempdir;
use wkas::commands::shared::questions::run_questions_to;
use wkas::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};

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
    no_color: bool,
) -> String {
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(
        root,
        all,
        topic_filter,
        open,
        answered,
        None,    // id
        None,    // answer (read mode)
        false,   // overwrite
        false,   // append
        json_mode,
        no_color,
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
    // Bare `wkas questions` (no flags) renders the digest — per-topic
    // grouping with next_decision and open-only questions. This covers
    // the relocated `asks` behaviour.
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
    assert_eq!(row["state"].as_str(), Some("active"));
    assert_eq!(row["next_decision"].as_str(), Some("address dtype budget"));
    assert_eq!(row["latest_cycle"].as_u64(), Some(1));
    // Only open question Q-001 should appear in the digest.
    let qs = row["open_questions"].as_array().unwrap();
    assert_eq!(qs.len(), 1, "only open questions in digest");
    assert_eq!(qs[0]["id"].as_str(), Some("Q-001"));
    assert!(row["stall_message"].is_null());
}

#[test]
fn questions_table_when_filtered() {
    // `wkas questions --topic alpha` (any filter flag) renders the flat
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
