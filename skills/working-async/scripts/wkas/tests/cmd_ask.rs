//! Integration tests for `wkas ask <topic> "<question>"`.
//!
//! Tests cover:
//! - first ask in an empty (or absent) `QUESTIONS.md` mints `Q-001`;
//! - subsequent asks auto-increment to `Q-002`, `Q-003`, …;
//! - the appended file round-trips through
//!   [`wkas::questions::parse_questions`] without losing fidelity;
//! - ask mid-cycle stamps `*asked: cycle-N*`;
//! - ask pre-cycle (no `cycles/` dir) omits the `asked:` line entirely;
//! - unknown topic surfaces a clear diagnostic.
//!
//! The handler does no git work, so each test runs against a plain
//! `tempfile::tempdir()` with a synthetic `__threads__/<slug>/` layout.

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use wkas::commands::llm::ask::run_ask;
use wkas::questions::parse_questions;
use wkas::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};

const TOPIC: &str = "alpha";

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

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/`. By default
/// no `cycles/` dir is created; tests that exercise the mid-cycle path
/// add one explicitly.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    // Intentionally no QUESTIONS.md — `append_question` creates it.
}

fn add_cycle_dir(root: &Path, slug: &str, n: u32) {
    let cycle_dir = root
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{n:03}"));
    fs::create_dir_all(&cycle_dir).unwrap();
}

fn read_questions(root: &Path, slug: &str) -> String {
    let p = root.join("__threads__").join(slug).join("QUESTIONS.md");
    fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn cmd_ask_first_question_mints_q001() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "what dtype budget?", dir.path(), false).expect("ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("## Q-001 what dtype budget?"),
        "expected Q-001 header, got: {body}"
    );
}

#[test]
fn cmd_ask_subsequent_questions_auto_increment() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "first?", dir.path(), false).unwrap();
    run_ask(TOPIC, "second?", dir.path(), false).unwrap();
    run_ask(TOPIC, "third?", dir.path(), false).unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(body.contains("## Q-001 first?"));
    assert!(body.contains("## Q-002 second?"));
    assert!(body.contains("## Q-003 third?"));
}

#[test]
fn cmd_ask_round_trips_through_parser() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 2);

    run_ask(TOPIC, "what dtype budget?", dir.path(), false).unwrap();
    run_ask(TOPIC, "batch size?", dir.path(), false).unwrap();

    let qpath = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join("QUESTIONS.md");
    let parsed = parse_questions(&qpath).expect("parser accepts written file");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].id, "Q-001");
    assert_eq!(parsed[0].prompt, "what dtype budget?");
    assert_eq!(parsed[0].asked_cycle, Some(2));
    assert!(parsed[0].is_open(), "newly minted question is open");
    assert_eq!(parsed[1].id, "Q-002");
    assert_eq!(parsed[1].prompt, "batch size?");
    assert_eq!(parsed[1].asked_cycle, Some(2));
}

#[test]
fn cmd_ask_mid_cycle_records_asked_cycle() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 5);

    run_ask(TOPIC, "blocking?", dir.path(), false).unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*asked: cycle-5*"),
        "expected `*asked: cycle-5*` line, got: {body}"
    );
}

#[test]
fn cmd_ask_pre_cycle_omits_asked_line() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    // No add_cycle_dir — pre-cycle ask.

    run_ask(TOPIC, "early thought?", dir.path(), false).unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        !body.contains("*asked:"),
        "pre-cycle ask must not emit `*asked:` line; got: {body}"
    );
    assert!(
        body.contains("## Q-001 early thought?"),
        "Q-001 still minted; got: {body}"
    );
}

#[test]
fn cmd_ask_unknown_topic_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));

    let err = run_ask("ghost", "won't land", dir.path(), false)
        .expect_err("unknown topic must error");
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
}
