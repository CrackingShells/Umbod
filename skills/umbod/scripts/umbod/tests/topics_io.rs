//! Integration tests for `topics::enumerate_topics`, `read_intent`,
//! `read_inbox`, `append_inbox`, and `clear_inbox`.
//!
//! Each test plants a synthetic project root under a `tempdir`, scaffolds
//! one or more `__threads__/<slug>/` directories with valid STATUS.md
//! frontmatter, and exercises the I/O surface. Concurrent-append safety
//! is checked by spawning N threads that hammer `append_inbox` in
//! parallel and verifying line count + line integrity at the end.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use tempfile::tempdir;
use umbod::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
use umbod::topics::{
    append_inbox, clear_inbox, enumerate_topics, read_inbox, read_intent, Topic, TopicsError,
};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str, state: TopicState) {
    let raw = format!(
        "---\ntopic: {slug}\nstate: {state}\n---\nshort body\n",
        slug = slug,
        state = match state {
            TopicState::Active => "active",
            TopicState::NeedsPiReview => "needs-pi-review",
            TopicState::PiReviewed => "pi-reviewed",
            TopicState::Blocked => "blocked",
            TopicState::Paused => "paused",
            TopicState::Stalled => "stalled",
            TopicState::Closed => "closed",
        }
    );
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: takes a `state: TopicState` parameter
/// that no other `scaffold_topic` copy in the suite has — a genuinely
/// different signature (three parameters, no return value), not a
/// duplicate of the `(project_root, slug) -> Topic` family found
/// elsewhere (`validate_aggregator.rs` et al.).
fn scaffold_topic(project_root: &Path, slug: &str, state: TopicState) {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug, state);
    fs::write(topic_dir.join("INTENT.md"), format!("intent for {slug}\n")).unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

// --- enumerate_topics -------------------------------------------------------

#[test]
fn topics_io_enumerate_returns_each_threads_subdir() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    scaffold_topic(dir.path(), "beta", TopicState::NeedsPiReview);
    scaffold_topic(dir.path(), "_errands", TopicState::Active);

    let topics = enumerate_topics(dir.path()).unwrap();
    let slugs: Vec<&str> = topics.iter().map(|t| t.slug.as_str()).collect();
    // Sorted by slug for determinism — `_errands` sorts before `alpha`
    // because `_` (0x5F) < `a` (0x61).
    assert_eq!(slugs, vec!["_errands", "alpha", "beta"]);
    assert_eq!(topics[0].status.state, TopicState::Active);
    assert_eq!(topics[1].status.state, TopicState::Active);
    assert_eq!(topics[2].status.state, TopicState::NeedsPiReview);
}

#[test]
fn topics_io_enumerate_includes_errands_as_regular_topic() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "_errands", TopicState::Active);
    let topics = enumerate_topics(dir.path()).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].slug, "_errands");
}

#[test]
fn topics_io_enumerate_skips_files_at_depth_one() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    fs::write(
        dir.path().join("__threads__").join("README.md"),
        "not a topic",
    )
    .unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topics = enumerate_topics(dir.path()).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].slug, "alpha");
}

#[test]
fn topics_io_enumerate_skips_dotfiles() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("__threads__").join(".hidden")).unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topics = enumerate_topics(dir.path()).unwrap();
    assert_eq!(topics.len(), 1);
}

#[test]
fn topics_io_enumerate_does_not_recurse_into_cycles() {
    // A `cycles/` dir under a topic is normal; enumeration must not
    // walk into it and try to parse `cycle-NNN/` as topics.
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    fs::create_dir_all(
        dir.path()
            .join("__threads__")
            .join("alpha")
            .join("cycles")
            .join("cycle-001"),
    )
    .unwrap();
    let topics = enumerate_topics(dir.path()).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].slug, "alpha");
}

#[test]
fn topics_io_enumerate_errors_when_threads_root_missing() {
    let dir = tempdir().unwrap();
    let err = enumerate_topics(dir.path()).unwrap_err();
    assert!(
        matches!(err, TopicsError::ThreadsRootMissing { .. }),
        "got: {err:?}"
    );
}

#[test]
fn topics_io_enumerate_errors_on_malformed_status() {
    let dir = tempdir().unwrap();
    let topic_dir = dir.path().join("__threads__").join("alpha");
    fs::create_dir_all(&topic_dir).unwrap();
    fs::write(topic_dir.join("STATUS.md"), "no frontmatter here\n").unwrap();
    let err = enumerate_topics(dir.path()).unwrap_err();
    assert!(matches!(err, TopicsError::StatusParse(_)), "got: {err:?}");
}

// --- read_intent / read_inbox -----------------------------------------------

#[test]
fn topics_io_read_intent_returns_file_contents() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = enumerate_topics(dir.path()).unwrap().pop().unwrap();
    let intent = read_intent(&topic).unwrap();
    assert_eq!(intent, "intent for alpha\n");
}

#[test]
fn topics_io_read_inbox_empty_initially() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = enumerate_topics(dir.path()).unwrap().pop().unwrap();
    let inbox = read_inbox(&topic).unwrap();
    assert_eq!(inbox, "");
}

// --- append_inbox -----------------------------------------------------------

fn first_topic(project_root: &Path) -> Topic {
    enumerate_topics(project_root).unwrap().into_iter().next().unwrap()
}

#[test]
fn topics_io_append_inbox_creates_and_writes_when_empty() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    append_inbox(&topic, "first entry").unwrap();
    let inbox = read_inbox(&topic).unwrap();
    assert_eq!(inbox, "first entry\n");
}

#[test]
fn topics_io_append_inbox_inserts_separator_when_prior_lacks_newline() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    fs::write(&topic.inbox_path, "no-trailing-newline").unwrap();
    append_inbox(&topic, "second").unwrap();
    let inbox = read_inbox(&topic).unwrap();
    assert_eq!(inbox, "no-trailing-newline\nsecond\n");
}

#[test]
fn topics_io_append_inbox_no_extra_separator_when_prior_has_newline() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    fs::write(&topic.inbox_path, "first\n").unwrap();
    append_inbox(&topic, "second").unwrap();
    let inbox = read_inbox(&topic).unwrap();
    assert_eq!(inbox, "first\nsecond\n");
}

#[test]
fn topics_io_append_inbox_preserves_explicit_trailing_newline_in_entry() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    append_inbox(&topic, "entry-with-own-newline\n").unwrap();
    let inbox = read_inbox(&topic).unwrap();
    assert_eq!(inbox, "entry-with-own-newline\n");
}

#[test]
fn topics_io_append_inbox_concurrent_writes_do_not_corrupt() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = Arc::new(first_topic(dir.path()));

    const N_THREADS: usize = 8;
    const PER_THREAD: usize = 25;
    let mut handles = Vec::with_capacity(N_THREADS);
    for tid in 0..N_THREADS {
        let topic = Arc::clone(&topic);
        handles.push(thread::spawn(move || {
            for i in 0..PER_THREAD {
                let entry = format!("t{tid}-i{i}");
                append_inbox(&topic, &entry).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let inbox = read_inbox(&topic).unwrap();
    let lines: Vec<&str> = inbox.lines().collect();
    assert_eq!(lines.len(), N_THREADS * PER_THREAD);
    // Every line must match `t<tid>-i<idx>`. Corruption from interleaved
    // writes shows up as malformed lines.
    for line in &lines {
        assert!(
            line.starts_with('t') && line.contains("-i"),
            "corrupt line: {line:?}"
        );
    }
    // Every (tid, i) pair must appear exactly once.
    let mut seen = std::collections::HashSet::new();
    for line in &lines {
        assert!(seen.insert((*line).to_owned()), "duplicate line: {line:?}");
    }
}

// --- clear_inbox ------------------------------------------------------------

#[test]
fn topics_io_clear_inbox_returns_prior_content_and_truncates() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    fs::write(&topic.inbox_path, "line one\nline two\n").unwrap();
    let prior = clear_inbox(&topic, None).unwrap();
    assert_eq!(prior, "line one\nline two\n");
    let after = read_inbox(&topic).unwrap();
    assert_eq!(after, "");
}

#[test]
fn topics_io_clear_inbox_archives_when_path_provided() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    fs::write(&topic.inbox_path, "to be archived\n").unwrap();
    let archive = topic.cycles_dir.join("cycle-001").join("INBOX_archived.md");
    let prior = clear_inbox(&topic, Some(&archive)).unwrap();
    assert_eq!(prior, "to be archived\n");
    let archived = fs::read_to_string(&archive).unwrap();
    assert_eq!(archived, "to be archived\n");
    assert_eq!(read_inbox(&topic).unwrap(), "");
}

#[test]
fn topics_io_clear_inbox_on_missing_file_returns_empty_string() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    fs::remove_file(&topic.inbox_path).unwrap();
    let prior = clear_inbox(&topic, None).unwrap();
    assert_eq!(prior, "");
    // The clear path created an empty INBOX (open with `create=true`).
    assert!(topic.inbox_path.exists());
    assert_eq!(read_inbox(&topic).unwrap(), "");
}

// --- Topic struct path computation ------------------------------------------

#[test]
fn topics_io_topic_paths_are_under_root() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let topic = first_topic(dir.path());
    assert!(topic.intent_path.ends_with("INTENT.md"));
    assert!(topic.inbox_path.ends_with("INBOX.md"));
    assert!(topic.questions_path.ends_with("QUESTIONS.md"));
    assert!(topic.status_path.ends_with("STATUS.md"));
    assert!(topic.cycles_dir.ends_with("cycles"));
    assert!(topic.root.ends_with("alpha"));
}

#[test]
fn topics_io_topic_status_fields_propagated() {
    let dir = tempdir().unwrap();
    let slug = "alpha";
    let topic_dir = dir.path().join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let raw = "---\ntopic: alpha\nstate: active\npriority: high\n---\nbody\n";
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();

    let topic = first_topic(dir.path());
    assert_eq!(topic.status.priority, Priority::High);
    assert_eq!(topic.status.review_cadence, ReviewCadence::PerCycle);
    let _ = StatusFrontmatter {
        topic: topic.slug.clone(),
        state: topic.status.state,
        priority: topic.status.priority,
        review_cadence: topic.status.review_cadence,
        stall_threshold: topic.status.stall_threshold,
        escalation_reason: topic.status.escalation_reason.clone(),
        proposed_resolution: topic.status.proposed_resolution,
    };
}
