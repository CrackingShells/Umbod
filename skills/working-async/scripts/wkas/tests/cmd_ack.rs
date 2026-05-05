//! Integration tests for `wkas ack <topic>`.
//!
//! Each test arranges a synthetic topic root under a `tempfile::tempdir()`
//! (no real git repo required — `run_ack` only touches the topic
//! directory and never commits) and exercises the handler. Assertions
//! cover: marker file is created, refusal on `paused` / `closed`, and
//! the auto-flip path picks the marker up as a
//! [`SignalClass::WkasAck`].

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use tempfile::tempdir;
use wkas::commands::pi::ack::run_ack;
use wkas::state::{
    auto_flip, classify_signal, AutoFlipEvent, Priority, ReviewCadence, SignalClass,
    SnapshotLoader, StatusFrontmatter, TopicState,
};

const TOPIC: &str = "alpha";

/// In-memory snapshot loader — `auto_flip` requires *some* loader, but
/// for the ack-marker path it never has to consult one.
#[derive(Default)]
struct EmptySnapshots;

impl SnapshotLoader for EmptySnapshots {
    fn load_snapshot(&self, _topic: &str, _cycle: u32) -> anyhow::Result<HashMap<String, Vec<u8>>> {
        Ok(HashMap::new())
    }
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

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` directory so `classify_signal`'s
/// `last_cycle_number` lookup resolves.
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

#[test]
fn cmd_ack_writes_marker_file_under_topic_dot_wkas_dir() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed from needs-pi-review");

    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    assert!(marker.is_file(), "ack marker must exist at {}", marker.display());
    let body = fs::read_to_string(&marker).unwrap();
    assert!(
        body.trim().len() >= 10,
        "marker body should contain a timestamp line, got: {body:?}"
    );
}

#[test]
fn cmd_ack_marker_classifies_as_wkas_ack_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed");

    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let snaps = EmptySnapshots;
    let signal = classify_signal(&topic_root, TOPIC, &snaps).expect("classify");
    assert_eq!(signal, SignalClass::WkasAck);
}

#[test]
fn cmd_ack_drives_auto_flip_needs_pi_review_to_active() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("ack must succeed");

    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let snaps = EmptySnapshots;
    let mut status = default_status(TOPIC, TopicState::NeedsPiReview);
    let events = auto_flip(&topic_root, &mut status, &snaps).expect("auto_flip");

    assert_eq!(status.state, TopicState::Active);
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        AutoFlipEvent::NeedsPiReviewToActive { signal: SignalClass::WkasAck }
    ));
}

#[test]
fn cmd_ack_refuses_when_paused() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Paused));

    let err = run_ack(TOPIC, dir.path(), false).expect_err("ack must refuse paused");
    let msg = err.to_string();
    assert!(msg.contains("paused"), "expected paused-refusal, got: {msg}");
    assert!(
        msg.contains("wkas resume"),
        "expected resume hint, got: {msg}"
    );

    // Marker must NOT have been written.
    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    assert!(!marker.exists(), "no marker should be written on refusal");
}

#[test]
fn cmd_ack_refuses_when_closed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Closed));

    let err = run_ack(TOPIC, dir.path(), false).expect_err("ack must refuse closed");
    let msg = err.to_string();
    assert!(msg.contains("closed"), "expected closed-refusal, got: {msg}");
    assert!(
        msg.contains("wkas reopen"),
        "expected reopen hint, got: {msg}"
    );
}

#[test]
fn cmd_ack_is_idempotent_overwrites_existing_marker() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::NeedsPiReview));

    run_ack(TOPIC, dir.path(), false).expect("first ack");
    let marker = dir
        .path()
        .join("__threads__")
        .join(TOPIC)
        .join(".wkas")
        .join("ack");
    let first = fs::read_to_string(&marker).unwrap();

    // A second ack should overwrite (truncate) without erroring.
    run_ack(TOPIC, dir.path(), false).expect("second ack");
    let second = fs::read_to_string(&marker).unwrap();
    // Both bodies are timestamps; either is acceptable so long as the
    // file is well-formed and non-empty.
    assert!(!first.trim().is_empty());
    assert!(!second.trim().is_empty());
}

#[test]
fn cmd_ack_errors_when_status_missing() {
    let dir = tempdir().unwrap();
    let topic_dir = dir.path().join("__threads__").join(TOPIC);
    fs::create_dir_all(&topic_dir).unwrap();
    // STATUS.md intentionally absent.

    let err = run_ack(TOPIC, dir.path(), false).expect_err("must surface missing STATUS");
    let msg = err.to_string();
    assert!(msg.contains("STATUS"), "expected STATUS in error, got: {msg}");
}
