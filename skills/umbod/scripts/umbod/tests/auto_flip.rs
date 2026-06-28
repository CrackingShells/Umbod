//! Integration tests for `state::auto_flip` and the stall counter.
//!
//! Each test sets up a synthetic topic root under `tempdir`, plants a
//! `cycle-NNN/` directory (so `last_cycle_number` resolves), wires an
//! in-memory [`SnapshotLoader`], and invokes `auto_flip`. Assertions
//! check both the mutated `StatusFrontmatter::state` and the returned
//! `AutoFlipEvent` list.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use tempfile::tempdir;
use umbod::state::{
    auto_flip, classify_signal, count_open_questions, increment_stall_counter, read_stall_counter,
    reset_stall_counter, AutoFlipEvent, Priority, ReviewCadence, SignalClass, SnapshotLoader,
    StatusFrontmatter, TopicState,
};

// ----- In-memory SnapshotLoader for tests -----------------------------------

#[derive(Default)]
struct MemSnapshots {
    /// Keyed by `(topic, cycle)`. Each value is the four PI files.
    by_key: HashMap<(String, u32), HashMap<String, Vec<u8>>>,
}

impl MemSnapshots {
    fn insert(&mut self, topic: &str, cycle: u32, files: HashMap<String, Vec<u8>>) {
        self.by_key.insert((topic.to_owned(), cycle), files);
    }
}

impl SnapshotLoader for MemSnapshots {
    fn load_snapshot(&self, topic: &str, cycle: u32) -> anyhow::Result<HashMap<String, Vec<u8>>> {
        Ok(self
            .by_key
            .get(&(topic.to_owned(), cycle))
            .cloned()
            .unwrap_or_default())
    }
}

// ----- Test fixtures --------------------------------------------------------

fn make_topic(root: &Path) {
    fs::create_dir_all(root.join("cycles").join("cycle-001")).unwrap();
}

fn fm(state: TopicState, threshold: u32) -> StatusFrontmatter {
    StatusFrontmatter {
        topic: "test-topic".to_owned(),
        state,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: threshold,
        escalation_reason: None,
        proposed_resolution: false,
    }
}

fn snapshot(intent: &str, inbox: &str, questions: &str, status: &str) -> HashMap<String, Vec<u8>> {
    let mut m = HashMap::new();
    m.insert("INTENT.md".to_owned(), intent.as_bytes().to_vec());
    m.insert("INBOX.md".to_owned(), inbox.as_bytes().to_vec());
    m.insert("QUESTIONS.md".to_owned(), questions.as_bytes().to_vec());
    m.insert("STATUS.md".to_owned(), status.as_bytes().to_vec());
    m
}

fn write_pi(root: &Path, intent: &str, inbox: &str, questions: &str, status: &str) {
    fs::write(root.join("INTENT.md"), intent).unwrap();
    fs::write(root.join("INBOX.md"), inbox).unwrap();
    fs::write(root.join("QUESTIONS.md"), questions).unwrap();
    fs::write(root.join("STATUS.md"), status).unwrap();
}

// ----- SignalClass classification tests -------------------------------------

#[test]
fn auto_flip_signal_class_resolution_shaped_predicate() {
    // `umbod ack` is no longer a signal class — it sets the `pi-reviewed`
    // state synchronously rather than leaving a marker to be inferred.
    assert!(SignalClass::QuestionAnswered { q_id: "Q-001".to_owned() }.is_resolution_shaped());
    assert!(SignalClass::IntentRevised.is_resolution_shaped());
    assert!(SignalClass::InboxReCycle { cycle: 1 }.is_resolution_shaped());
    assert!(!SignalClass::Ambient.is_resolution_shaped());
    assert!(!SignalClass::None.is_resolution_shaped());
}

#[test]
fn auto_flip_classify_intent_revised() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent v2", "i", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent v1", "i", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::IntentRevised);
}

#[test]
fn auto_flip_classify_inbox_re_cycle() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(
        dir.path(),
        "intent",
        "previous note\nre: cycle-001 looks good\n",
        "q",
        "s",
    );

    let mut snaps = MemSnapshots::default();
    snaps.insert(
        "test-topic",
        1,
        snapshot("intent", "previous note\n", "q", "s"),
    );

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::InboxReCycle { cycle: 1 });
}

#[test]
fn auto_flip_classify_question_answered() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let questions_v2 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:* float32 fits the budget.\n";
    write_pi(dir.path(), "intent", "i", questions_v2, "s");

    let mut snaps = MemSnapshots::default();
    let questions_v1 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:*\n";
    snaps.insert("test-topic", 1, snapshot("intent", "i", questions_v1, "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(
        signal,
        SignalClass::QuestionAnswered {
            q_id: "Q-001".to_owned()
        }
    );
}

#[test]
fn auto_flip_classify_ambient_inbox_diff() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "freeform note\n", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::Ambient);
}

#[test]
fn auto_flip_classify_no_signal_when_pi_files_match_snapshot() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "inbox", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "inbox", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::None);
}

// ----- auto_flip rule tests -------------------------------------------------

#[test]
fn auto_flip_rule1_needs_pi_review_to_active_on_resolution_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let q_v2 = "## Q-001 dtype?\n*asked: cycle-001*\n*answer:* f32.\n";
    write_pi(dir.path(), "intent", "i", q_v2, "s");

    let mut snaps = MemSnapshots::default();
    let q_v1 = "## Q-001 dtype?\n*asked: cycle-001*\n*answer:*\n";
    snaps.insert("test-topic", 1, snapshot("intent", "i", q_v1, "s"));

    let mut status = fm(TopicState::NeedsPiReview, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::Active);
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        AutoFlipEvent::NeedsPiReviewToActive {
            signal: SignalClass::QuestionAnswered { .. }
        }
    ));
}

#[test]
fn auto_flip_rule1_no_flip_on_ambient_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "freeform note\n", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "", "q", "s"));

    let mut status = fm(TopicState::NeedsPiReview, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::NeedsPiReview);
    assert!(events.is_empty());
}

#[test]
fn auto_flip_rule2_blocked_to_active_when_all_questions_answered() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let q = "## Q-001 a?\n*answer:* yes.\n\n## Q-002 b?\n*answer:* also yes.\n";
    write_pi(dir.path(), "intent", "i", q, "s");

    let snaps = MemSnapshots::default();
    let mut status = fm(TopicState::Blocked, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::Active);
    assert_eq!(events, vec![AutoFlipEvent::BlockedToActive]);
}

#[test]
fn auto_flip_rule2_no_flip_when_open_question_remains() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let q = "## Q-001 a?\n*answer:* yes.\n\n## Q-002 b?\n*answer:*\n";
    write_pi(dir.path(), "intent", "i", q, "s");

    let snaps = MemSnapshots::default();
    let mut status = fm(TopicState::Blocked, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::Blocked);
    assert!(events.is_empty());
    assert_eq!(count_open_questions(dir.path()).unwrap(), 1);
}

#[test]
fn auto_flip_rule3_stalled_does_not_auto_flip_on_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    // Plant a strong resolution-shaped signal (INTENT.md revised).
    write_pi(dir.path(), "intent v2", "i", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent v1", "i", "q", "s"));
    let mut status = fm(TopicState::Stalled, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(
        status.state,
        TopicState::Stalled,
        "Stalled must require explicit umbod resume"
    );
    assert!(events.is_empty());
}

#[test]
fn auto_flip_pi_reviewed_is_noop_at_wake() {
    // `pi-reviewed` is wake-eligible and consumed at begin-cycle, NOT at
    // wake — auto_flip must leave it untouched even with a fresh signal.
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent v2", "i", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent v1", "i", "q", "s"));
    let mut status = fm(TopicState::PiReviewed, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::PiReviewed);
    assert!(events.is_empty());
}

// ----- Stall counter tests --------------------------------------------------

#[test]
fn auto_flip_stall_counter_starts_at_zero_when_missing() {
    let dir = tempdir().unwrap();
    assert_eq!(read_stall_counter(dir.path()).unwrap(), 0);
}

#[test]
fn auto_flip_stall_counter_increment_round_trip() {
    let dir = tempdir().unwrap();
    assert_eq!(increment_stall_counter(dir.path()).unwrap(), 1);
    assert_eq!(increment_stall_counter(dir.path()).unwrap(), 2);
    assert_eq!(read_stall_counter(dir.path()).unwrap(), 2);
}

#[test]
fn auto_flip_stall_counter_reset_zeroes() {
    let dir = tempdir().unwrap();
    increment_stall_counter(dir.path()).unwrap();
    increment_stall_counter(dir.path()).unwrap();
    reset_stall_counter(dir.path()).unwrap();
    assert_eq!(read_stall_counter(dir.path()).unwrap(), 0);
}

#[test]
fn auto_flip_stall_threshold_flips_active_to_stalled() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "i", "q", "s");

    // Bring counter to threshold == 3.
    increment_stall_counter(dir.path()).unwrap();
    increment_stall_counter(dir.path()).unwrap();
    increment_stall_counter(dir.path()).unwrap();
    assert_eq!(read_stall_counter(dir.path()).unwrap(), 3);

    let snaps = MemSnapshots::default();
    let mut status = fm(TopicState::Active, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::Stalled);
    assert_eq!(
        events,
        vec![AutoFlipEvent::FlippedToStalled { counter: 3 }]
    );
}

#[test]
fn auto_flip_stall_below_threshold_no_flip() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "i", "q", "s");
    increment_stall_counter(dir.path()).unwrap();
    increment_stall_counter(dir.path()).unwrap();

    let snaps = MemSnapshots::default();
    let mut status = fm(TopicState::Active, 3);
    let events = auto_flip(dir.path(), &mut status, &snaps).unwrap();
    assert_eq!(status.state, TopicState::Active);
    assert!(events.is_empty());
}

// ----- count_open_questions edge cases --------------------------------------

#[test]
fn auto_flip_count_open_zero_when_questions_file_absent() {
    let dir = tempdir().unwrap();
    assert_eq!(count_open_questions(dir.path()).unwrap(), 0);
}

#[test]
fn auto_flip_count_open_mixed_questions() {
    let dir = tempdir().unwrap();
    let q = "## Q-001 a?\n*answer:*\n\n## Q-002 b?\n*answer:* yes.\n\n## Q-003 c?\n*answer:*   \n";
    fs::write(dir.path().join("QUESTIONS.md"), q).unwrap();
    assert_eq!(count_open_questions(dir.path()).unwrap(), 2);
}
