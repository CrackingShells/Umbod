//! Integration tests for `state::classify_signal` and
//! `SignalClass::is_resolution_shaped`.
//!
//! `tests/auto_flip.rs` originally covered these alongside the (now
//! retired) `state::auto_flip` engine and `AutoFlipEvent`. This file
//! re-homes the SURVIVING coverage — `classify_signal` and the
//! `is_resolution_shaped` predicate are both still live (consumed by
//! `commands::llm::finish_cycle`'s stall-counter reset logic) even
//! though the auto-flip engine that used to apply their output at wake
//! time is gone. See the `test_realignment` roadmap leaf.
//!
//! Each test sets up a synthetic topic root under `tempdir`, plants a
//! `cycles/cycle-001/` directory (so `last_cycle_number` resolves), wires
//! an in-memory [`SnapshotLoader`], and invokes `classify_signal`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use tempfile::tempdir;
use umbod::state::{classify_signal, SignalClass, SnapshotLoader};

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

// ----- Test fixtures ---------------------------------------------------------

/// NOT a duplicate of the 8-copy `make_topic(root, slug, fm)` family
/// elsewhere in the suite (`cmd_ack.rs` et al.) — this is a NAME
/// COLLISION: single-parameter, no `slug`/frontmatter at all. Left as
/// its own local fixture rather than being folded into anything.
fn make_topic(root: &Path) {
    fs::create_dir_all(root.join("cycles").join("cycle-001")).unwrap();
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

// ----- is_resolution_shaped predicate ---------------------------------------

#[test]
fn signal_classify_is_resolution_shaped_predicate() {
    // `umbod ack` is no longer a signal class — it sets the `pi-reviewed`
    // state synchronously rather than leaving a marker to be inferred.
    assert!(SignalClass::QuestionAnswered { q_id: "Q-001".to_owned() }.is_resolution_shaped());
    // Added by the ripple-integrity leaf (D5/D6/D13): a PI dismissal is
    // the positive case of the same resolution-shaped predicate — see
    // `pi_dismissal_resets_stall_counter` in `finish_cycle_stall.rs` for
    // the end-to-end proof that this flows through to the stall counter.
    assert!(SignalClass::QuestionDismissed { q_id: "Q-001".to_owned() }.is_resolution_shaped());
    assert!(SignalClass::IntentRevised.is_resolution_shaped());
    assert!(SignalClass::InboxReCycle { cycle: 1 }.is_resolution_shaped());
    assert!(!SignalClass::Ambient.is_resolution_shaped());
    assert!(!SignalClass::None.is_resolution_shaped());
}

// ----- SignalClass classification: one test per variant ---------------------

#[test]
fn signal_classify_intent_revised() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent v2", "i", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent v1", "i", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::IntentRevised);
}

#[test]
fn signal_classify_inbox_re_cycle() {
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
fn signal_classify_question_answered() {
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
fn signal_classify_ambient_inbox_diff() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "freeform note\n", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::Ambient);
}

#[test]
fn signal_classify_no_signal_when_pi_files_match_snapshot() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    write_pi(dir.path(), "intent", "inbox", "q", "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "inbox", "q", "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(signal, SignalClass::None);
}

// ----- ripple-integrity: dismissal is not an answer; PI-only dismissal -----
//
// See `agent_withdraw_does_not_reset_stall_counter` /
// `pi_dismissal_resets_stall_counter` in `cmd_finish_cycle.rs` for the
// end-to-end proof through the actual `finish-cycle` stall counter; these
// tests pin the classification layer `update_stall_counter` reads from.

/// The primary fix: a bare dismissal (any actor, or an unparseable one)
/// must never be classified `QuestionAnswered` even though it makes
/// `is_open()` false. Before the fix, `detect_question_answered` guarded
/// on `is_open()` instead of `answer.is_some()`, so this exact
/// transition was misreported as an answer — a resolution-shaped signal
/// that resets the stall counter.
#[test]
fn detect_question_answered_ignores_bare_dismissal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let questions_v1 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:*\n";
    let questions_v2 = "## Q-001 ~~what dtype?~~\n*asked: cycle-001*\n\
                         *dismissed: moot \u{2014} agent, 2026-06-01*\n*answer:*\n";
    write_pi(dir.path(), "intent", "i", questions_v2, "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "i", questions_v1, "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(
        signal,
        SignalClass::None,
        "a bare dismissal must never classify as QuestionAnswered — that would let \
         an agent reset its own stall brake with `--withdraw`: {signal:?}",
    );
}

/// The secondary fix's positive case: a PI-signed tombstone classifies
/// as `QuestionDismissed` (resolution-shaped).
#[test]
fn signal_classify_question_dismissed_by_pi() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let questions_v1 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:*\n";
    let questions_v2 = "## Q-001 ~~what dtype?~~\n*asked: cycle-001*\n\
                         *dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n";
    write_pi(dir.path(), "intent", "i", questions_v2, "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "i", questions_v1, "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(
        signal,
        SignalClass::QuestionDismissed { q_id: "Q-001".to_owned() },
    );
}

/// The secondary fix's negative case, security property: neither an
/// agent withdrawal nor an unparseable tombstone signature is ever
/// classified `QuestionDismissed` — only `actor == Some(Pi)` is.
#[test]
fn signal_classify_agent_withdrawal_is_not_question_dismissed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let questions_v1 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:*\n";
    let questions_v2 = "## Q-001 ~~what dtype?~~\n*asked: cycle-001*\n\
                         *dismissed: moot \u{2014} agent, 2026-06-01*\n*answer:*\n";
    write_pi(dir.path(), "intent", "i", questions_v2, "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "i", questions_v1, "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert!(
        !matches!(signal, SignalClass::QuestionDismissed { .. }),
        "an agent withdrawal must never classify as QuestionDismissed: {signal:?}",
    );
    assert_eq!(signal, SignalClass::None);
}

#[test]
fn signal_classify_unparseable_dismissal_signature_is_not_question_dismissed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path());
    let questions_v1 = "## Q-001 what dtype?\n*asked: cycle-001*\n*answer:*\n";
    let questions_v2 =
        "## Q-001 ~~what dtype?~~\n*asked: cycle-001*\n*dismissed: no signature here*\n*answer:*\n";
    write_pi(dir.path(), "intent", "i", questions_v2, "s");

    let mut snaps = MemSnapshots::default();
    snaps.insert("test-topic", 1, snapshot("intent", "i", questions_v1, "s"));

    let signal = classify_signal(dir.path(), "test-topic", &snaps).unwrap();
    assert_eq!(
        signal,
        SignalClass::None,
        "an unparseable tombstone signature must never classify as QuestionDismissed: {signal:?}",
    );
}
