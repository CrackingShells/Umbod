//! Integration tests for `umbod ask <topic> "<question>" [--hard]`.
//!
//! Tests cover:
//! - first ask in an empty (or absent) `QUESTIONS.md` mints `Q-001`;
//! - subsequent asks auto-increment to `Q-002`, `Q-003`, …;
//! - the appended file round-trips through
//!   [`umbod::questions::parse_questions`] without losing fidelity;
//! - ask mid-cycle stamps `*asked: cycle-N*`;
//! - ask pre-cycle (no `cycles/` dir) omits the `asked:` line entirely;
//! - unknown topic surfaces a clear diagnostic;
//! - default ask records `*priority: soft*`;
//! - `--hard` ask records `*priority: hard*`.
//!
//! The handler does no git work, so each test runs against a plain
//! `tempfile::tempdir()` with a synthetic `__threads__/<slug>/` layout.
//!
//! Coverage for how soft/hard question priority interacts with the
//! (now-retired) state-machine auto-flip engine used to live here too;
//! it was removed when `wake` + `state::auto_flip` were retired (see
//! the `retire_wake_autoflip` roadmap leaf) and is not reproduced here.

mod common;

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::ask::run_ask;
use umbod::questions::{parse_questions, QuestionPriority};
use umbod::ux::color::ColorConfig;
use umbod::state::{StatusFrontmatter, TopicState};

const TOPIC: &str = "alpha";

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/`. By default
/// no `cycles/` dir is created; tests that exercise the mid-cycle path
/// add one explicitly.
/// NOT moved to `tests/common`: omits `cycles/cycle-001/` and
/// `QUESTIONS.md` (this file's `append_question` creates the latter) --
/// a real divergence from the other `make_topic` copies, not cosmetic
/// -- so the family as a whole stays put. See `cmd_ack.rs`'s copy for
/// the one pair that IS byte-identical.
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "what dtype budget?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("## Q-001 what dtype budget?"),
        "expected Q-001 header, got: {body}"
    );
}

#[test]
fn cmd_ask_subsequent_questions_auto_increment() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "first?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_ask(TOPIC, "second?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_ask(TOPIC, "third?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(body.contains("## Q-001 first?"));
    assert!(body.contains("## Q-002 second?"));
    assert!(body.contains("## Q-003 third?"));
}

#[test]
fn cmd_ask_round_trips_through_parser() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 2);

    run_ask(TOPIC, "what dtype budget?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_ask(TOPIC, "batch size?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 5);

    run_ask(TOPIC, "blocking?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*asked: cycle-005*"),
        "expected zero-padded `*asked: cycle-005*` line, got: {body}"
    );
}

#[test]
fn cmd_ask_pre_cycle_omits_asked_line() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    // No add_cycle_dir — pre-cycle ask.

    run_ask(TOPIC, "early thought?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let err = run_ask("ghost", "won't land", false, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("unknown topic must error");
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
}

// ----------------------------------------------------------------------------
// Soft / hard priority
// ----------------------------------------------------------------------------

fn topic_root(root: &Path, slug: &str) -> std::path::PathBuf {
    root.join("__threads__").join(slug)
}

#[test]
fn ask_default_writes_soft_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "decision pending?", false, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*priority: soft*"),
        "default ask must write *priority: soft*; got: {body}"
    );
    let qs = parse_questions(&topic_root(dir.path(), TOPIC).join("QUESTIONS.md")).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].priority, QuestionPriority::Soft);
}

#[test]
fn ask_hard_writes_hard_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(TOPIC, "blocking?", true, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("hard ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*priority: hard*"),
        "--hard ask must write *priority: hard*; got: {body}"
    );
    let qs = parse_questions(&topic_root(dir.path(), TOPIC).join("QUESTIONS.md")).unwrap();
    assert_eq!(qs[0].priority, QuestionPriority::Hard);
}
