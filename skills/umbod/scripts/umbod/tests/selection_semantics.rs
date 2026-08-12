//! Integration tests locking the new-semantics selection contract
//! introduced by the `umbod-next-standardization` campaign:
//!
//! (a) a `needs-pi-review` topic is excluded from selection — even with
//!     a resolution-shaped PI edit already on disk — until an explicit
//!     `umbod ack` moves it to `pi-reviewed`;
//! (b) an otherwise-eligible topic (`active` / `pi-reviewed`) with an
//!     open *hard* question is excluded (derived blocked-ness).
//!
//! Each behavior is exercised at both entry points named in the leaf
//! spec: the pure [`select_next_topic`] ranking pipeline and the
//! `umbod next` command surface ([`run_next_to`]).

mod common;

use std::fs;
use std::path::Path;

use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::next::run_next_to;
use umbod::state::{StatusFrontmatter, TopicState};
use umbod::topics::{enumerate_topics, select_next_topic, CycleClock, Topic};
use umbod::ux::color::ColorConfig;

// --- fixtures ----------------------------------------------------------------

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` directory (so a resolution-shaped edit has a
/// baseline cycle to be classified against, mirroring real topics that
/// have completed at least one cycle before landing in `needs-pi-review`).
/// NOT moved to `tests/common`: byte-identical to `cmd_ack.rs`'s copy
/// -- see that file's doc comment for why even this identical pair is
/// left in place rather than partially consolidating the 8-copy
/// `make_topic` family.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(topic_dir.join("cycles").join("cycle-001")).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

/// Overwrite `slug`'s `QUESTIONS.md` with an *already-answered* question
/// — a "resolution-shaped" PI edit under the old (retired) auto-flip
/// classification. Selection must never react to this: reactivation
/// requires an explicit `umbod ack`.
fn write_resolution_shaped_edit(root: &Path, slug: &str) {
    fs::write(
        root.join("__threads__").join(slug).join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 Already answered?\n*answer:* yes\n\n",
    )
    .unwrap();
}

/// Write an open *hard* question (no `*priority:*` line → defaults to
/// hard) to `slug`'s `QUESTIONS.md`.
fn write_open_hard_question(root: &Path, slug: &str) {
    fs::write(
        root.join("__threads__").join(slug).join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 Open hard question?\n*answer:*\n\n",
    )
    .unwrap();
}

/// Write a *dismissed*, still-unanswered hard question to `slug`'s
/// `QUESTIONS.md` — the same shape [`write_open_hard_question`] writes,
/// except the question also carries a PI-signed `*dismissed:*`
/// tombstone. `Question::is_open()` composes over `Question::status()`
/// (dismissed > answered > open) with no special-casing needed here, so
/// this is the "free ripple" the ripple-integrity leaf's model change is
/// supposed to buy: a dismissed-but-unanswered hard question must NOT
/// gate selection the way an open one does.
fn write_dismissed_hard_question(root: &Path, slug: &str) {
    fs::write(
        root.join("__threads__").join(slug).join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 ~~Open hard question?~~\n\
         *dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n",
    )
    .unwrap();
}

#[derive(Default)]
struct StubClock;

impl CycleClock for StubClock {
    fn last_cycle_mtime(&self, _topic: &Topic) -> Option<std::time::SystemTime> {
        None
    }
}

fn run_next_json(root: &Path) -> Value {
    let mut buf: Vec<u8> = Vec::new();
    run_next_to(root, false, OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("umbod next must succeed");
    serde_json::from_slice(&buf).expect("umbod next --json must parse")
}

// ---------------------------------------------------------------------------
// (a) needs-pi-review excluded until `umbod ack`
// ---------------------------------------------------------------------------

#[test]
fn selection_semantics_needs_pi_review_excluded_via_select_next_topic_until_ack() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::NeedsPiReview));
    write_resolution_shaped_edit(dir.path(), "alpha");

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock;
    assert!(
        select_next_topic(topics, &clock).is_none(),
        "needs-pi-review must stay excluded despite a resolution-shaped edit",
    );

    run_ack("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("ack must succeed");

    let topics_after = enumerate_topics(dir.path()).unwrap();
    let pick = select_next_topic(topics_after, &clock)
        .expect("pi-reviewed (post-ack) must be selectable");
    assert_eq!(pick.slug, "alpha");
}

#[test]
fn selection_semantics_needs_pi_review_excluded_via_umbod_next_until_ack() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::NeedsPiReview));
    write_resolution_shaped_edit(dir.path(), "alpha");

    let before = run_next_json(dir.path());
    assert!(
        before["winner"].is_null(),
        "umbod next must report no winner before ack, got: {before}",
    );

    run_ack("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("ack must succeed");

    let after = run_next_json(dir.path());
    assert_eq!(
        after["winner"], "alpha",
        "umbod next must select the topic once ack moves it to pi-reviewed",
    );
}

// ---------------------------------------------------------------------------
// (b) open hard question excludes an otherwise-eligible topic
// ---------------------------------------------------------------------------

#[test]
fn selection_semantics_open_hard_question_excludes_via_select_next_topic() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "blocked-ish", &common::default_status("blocked-ish", TopicState::Active));
    write_open_hard_question(dir.path(), "blocked-ish");
    make_topic(dir.path(), "clear", &common::default_status("clear", TopicState::Active));

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock;
    let pick = select_next_topic(topics, &clock)
        .expect("the topic with no open hard question must remain selectable");
    assert_eq!(
        pick.slug, "clear",
        "the topic with an open hard question must be excluded",
    );
}

#[test]
fn selection_semantics_open_hard_question_excludes_via_umbod_next() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "blocked-ish", &common::default_status("blocked-ish", TopicState::PiReviewed));
    write_open_hard_question(dir.path(), "blocked-ish");
    make_topic(dir.path(), "clear", &common::default_status("clear", TopicState::Active));

    let mut buf: Vec<u8> = Vec::new();
    run_next_to(
        dir.path(),
        true,
        OutputMode::Json,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("umbod next --explain must succeed");
    let parsed: Value = serde_json::from_slice(&buf).unwrap();

    assert_eq!(
        parsed["winner"], "clear",
        "the eligible topic without open hard questions must win, got: {parsed}",
    );
    let trace = parsed["trace"].as_array().expect("trace array");
    let blocked_row = trace
        .iter()
        .find(|c| c["topic"] == "blocked-ish")
        .expect("blocked-ish must appear in the trace");
    let reason = blocked_row["excluded_reason"]
        .as_str()
        .expect("blocked-ish must carry an exclusion reason");
    assert!(
        reason.contains("open hard question"),
        "exclusion reason must be derived from the open hard question, got: {reason}",
    );
}

// ---------------------------------------------------------------------------
// (c) a dismissed-but-unanswered hard question is eligible (free ripple)
// ---------------------------------------------------------------------------

/// Independent proof that dismissing the last open hard question makes
/// the topic `umbod next`-eligible, WITHOUT `topic_eligibility` or
/// `count_open_hard_questions` needing any dismissal-specific code —
/// they compose over `Question::is_open()`/`status()`, which already
/// treats `Dismissed` as not-open. If this test ever needs a code
/// change in `selection.rs` to pass, that is a regression in the
/// "for free" property this leaf's model relies on.
#[test]
fn topic_eligibility_dismissed_hard_question_is_eligible() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "was-blocked", &common::default_status("was-blocked", TopicState::Active));
    write_dismissed_hard_question(dir.path(), "was-blocked");

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock;
    let pick = select_next_topic(topics, &clock)
        .expect("dismissing the sole open hard question must make the topic selectable");
    assert_eq!(pick.slug, "was-blocked");
}
