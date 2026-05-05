//! Integration tests for `wkas inbox-ack <topic> --items i1,i2,...`.
//!
//! Tests cover:
//! - happy path: 3 entries written, ack 2 → INBOX has 1 left,
//!   `cycle-NNN/INBOX-consumed.md` archives the 2 acked entries;
//! - mismatch refusal: ack with a bogus hash → error, INBOX untouched;
//! - concurrent append during ack: a thread that calls
//!   `append_inbox` while ack runs blocks on the flock and its entry
//!   survives in the post-ack INBOX;
//! - multi-pass ack within one cycle appends to the archive rather
//!   than overwriting it.
//!
//! The handler does no git work, so each test runs against a plain
//! `tempfile::tempdir()` with a synthetic `__threads__/<slug>/` layout
//! plus a pre-created `cycles/cycle-001/` so the archive target is
//! deterministic.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;

use tempfile::tempdir;
use wkas::commands::llm::inbox_ack::{entry_digest, run_inbox_ack, split_entries};
use wkas::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
use wkas::topics::{append_inbox, enumerate_topics};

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

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` so `latest_cycle` resolves the archive target
/// deterministically.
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
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

fn read_inbox(root: &Path, slug: &str) -> String {
    fs::read_to_string(root.join("__threads__").join(slug).join("INBOX.md")).unwrap()
}

fn read_archive(root: &Path, slug: &str, cycle: u32) -> String {
    let p = root
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{cycle:03}"))
        .join("INBOX-consumed.md");
    fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn cmd_inbox_ack_happy_path_archives_and_clears_acked_entries() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    // Real INBOX entries are blank-line separated multi-line blocks
    // (the PI `wkas inbox` writer emits timestamp + body + blank
    // line). Mirror that shape here so `split_entries` sees three
    // distinct entries.
    append_inbox(&topic, "ts-1\nfirst entry\n\n").unwrap();
    append_inbox(&topic, "ts-2\nsecond entry\n\n").unwrap();
    append_inbox(&topic, "ts-3\nthird entry\n\n").unwrap();

    let inbox = read_inbox(dir.path(), TOPIC);
    let entries = split_entries(&inbox);
    assert_eq!(entries.len(), 3, "three entries present, got: {inbox}");
    let h_first = entry_digest(&entries[0]);
    let h_third = entry_digest(&entries[2]);

    run_inbox_ack(
        TOPIC,
        &[h_first.clone(), h_third.clone()],
        dir.path(),
        false,
    )
    .expect("inbox-ack must succeed");

    let after = read_inbox(dir.path(), TOPIC);
    let after_entries = split_entries(&after);
    assert_eq!(
        after_entries.len(),
        1,
        "one entry left after ack, got: {after}"
    );
    assert!(
        after_entries[0].contains("second entry"),
        "the unacked entry survives, got: {after}"
    );

    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(archive.contains("first entry"), "first entry archived");
    assert!(archive.contains("third entry"), "third entry archived");
    assert!(
        !archive.contains("second entry"),
        "unacked entry must not be in archive"
    );
}

#[test]
fn cmd_inbox_ack_mismatch_refuses_and_leaves_inbox_untouched() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-1\nreal entry one\n\n").unwrap();
    append_inbox(&topic, "ts-2\nreal entry two\n\n").unwrap();
    let before = read_inbox(dir.path(), TOPIC);

    let bogus = "0".repeat(64);
    let err = run_inbox_ack(TOPIC, std::slice::from_ref(&bogus), dir.path(), false)
        .expect_err("mismatched id must error");
    // anyhow's Display shows only the top context; the structured
    // mismatch message lives in the source chain.
    let chain = format!("{err:#}");
    assert!(
        chain.contains(&bogus) || chain.contains("did not match"),
        "expected mismatch diagnostic in error chain, got: {chain}"
    );

    let after = read_inbox(dir.path(), TOPIC);
    assert_eq!(before, after, "INBOX must be unchanged on refusal");
    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(
        archive.is_empty(),
        "no archive must be written on refusal, got: {archive}"
    );
}

#[test]
fn cmd_inbox_ack_concurrent_append_survives_under_flock() {
    // We seed INBOX with three entries, snapshot their digests, then
    // race two operations against each other under a barrier:
    //   thread A: run_inbox_ack on the first two digests;
    //   thread B: append a new entry via topics::append_inbox.
    // The flock in `run_inbox_ack` serialises with `append_inbox`, so
    // exactly one ordering wins; either way:
    //   - the appended entry must be present in the post-ack INBOX
    //     (never lost);
    //   - the two acked entries must end up in the archive;
    //   - the third pre-existing (unacked) entry must also survive.

    let dir = Arc::new(tempdir().unwrap());
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-A\npre-A body\n\n").unwrap();
    append_inbox(&topic, "ts-B\npre-B body\n\n").unwrap();
    append_inbox(&topic, "ts-C\npre-C body\n\n").unwrap();

    let inbox = read_inbox(dir.path(), TOPIC);
    let entries = split_entries(&inbox);
    let h_a = entry_digest(&entries[0]);
    let h_b = entry_digest(&entries[1]);

    let dir_a = Arc::clone(&dir);
    let topic_b = topic.clone();
    let barrier = Arc::new(Barrier::new(2));
    let bar_a = Arc::clone(&barrier);
    let bar_b = Arc::clone(&barrier);

    let handle_a = thread::spawn(move || {
        bar_a.wait();
        run_inbox_ack(TOPIC, &[h_a, h_b], dir_a.path(), false).expect("ack ok");
    });
    let handle_b = thread::spawn(move || {
        bar_b.wait();
        // Spin a few times to widen the race window — at least one
        // iteration is guaranteed to overlap with the ack's lock hold.
        for i in 0..3 {
            let entry = format!("ts-late-{i}\nlate entry {i}\n\n");
            append_inbox(&topic_b, &entry).expect("append ok");
        }
    });

    handle_a.join().expect("ack thread");
    handle_b.join().expect("append thread");

    let after = read_inbox(dir.path(), TOPIC);
    // Pre-existing third entry survives.
    assert!(
        after.contains("pre-C body"),
        "pre-C must survive the ack, got: {after}"
    );
    // Every late entry survives.
    for i in 0..3 {
        assert!(
            after.contains(&format!("late entry {i}")),
            "late entry {i} must survive (concurrent append lost), got: {after}"
        );
    }
    // The acked entries are out of INBOX.
    assert!(
        !after.contains("pre-A body"),
        "pre-A was acked; must not remain in INBOX, got: {after}"
    );
    assert!(
        !after.contains("pre-B body"),
        "pre-B was acked; must not remain in INBOX, got: {after}"
    );

    // Archive carries the two acked entries.
    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(archive.contains("pre-A body"), "pre-A archived");
    assert!(archive.contains("pre-B body"), "pre-B archived");
}

#[test]
fn cmd_inbox_ack_multi_pass_within_cycle_appends_to_archive() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-1\nbatch-1 entry\n\n").unwrap();
    append_inbox(&topic, "ts-2\nbatch-2 entry\n\n").unwrap();

    // First pass: ack batch-1.
    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    let h1 = entry_digest(&entries[0]);
    run_inbox_ack(TOPIC, &[h1], dir.path(), false).unwrap();

    // Second pass: ack batch-2. Archive must now contain BOTH entries.
    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    assert_eq!(entries.len(), 1, "only batch-2 left after first ack");
    let h2 = entry_digest(&entries[0]);
    run_inbox_ack(TOPIC, &[h2], dir.path(), false).unwrap();

    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(
        archive.contains("batch-1 entry"),
        "first-pass entry preserved in archive after second pass, got: {archive}"
    );
    assert!(
        archive.contains("batch-2 entry"),
        "second-pass entry appended to archive, got: {archive}"
    );

    let final_inbox = read_inbox(dir.path(), TOPIC);
    let final_entries = split_entries(&final_inbox);
    assert!(
        final_entries.is_empty(),
        "INBOX empty after both passes, got entries: {final_entries:?}"
    );
}

#[test]
fn cmd_inbox_ack_unknown_topic_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));

    let bogus = "0".repeat(64);
    let err = run_inbox_ack("ghost", &[bogus], dir.path(), false)
        .expect_err("unknown topic must error");
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
}

#[test]
fn cmd_inbox_ack_empty_items_is_noop() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-x\nuntouched\n\n").unwrap();
    let before = read_inbox(dir.path(), TOPIC);

    run_inbox_ack(TOPIC, &[], dir.path(), false).expect("empty ack succeeds");

    let after = read_inbox(dir.path(), TOPIC);
    assert_eq!(before, after, "INBOX unchanged on empty items");
    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(archive.is_empty(), "no archive on empty items");
}
