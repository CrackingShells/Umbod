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
    append_inbox, clear_inbox, enumerate_topics, enumerate_topics_lenient, load_topic, read_inbox,
    read_intent, Topic, TopicsError,
};
use umbod::ux::error::UmbodError;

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

/// STRENGTHENED (per_topic_isolation): enumeration stays strict now that
/// it is a wrapper over the lenient walk. A healthy sibling does not
/// rescue it, and with two broken topics it fails on the first in slug
/// order — the file the old strict walk stopped at.
#[test]
fn topics_io_enumerate_stays_strict_and_fails_on_first_broken_in_slug_order() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    for slug in ["delta", "beta"] {
        let topic_dir = dir.path().join("__threads__").join(slug);
        fs::create_dir_all(&topic_dir).unwrap();
        fs::write(topic_dir.join("STATUS.md"), "no frontmatter here\n").unwrap();
    }
    let err = enumerate_topics(dir.path()).unwrap_err();
    assert!(matches!(err, TopicsError::StatusParse(_)), "got: {err:?}");
    let msg = err.to_string();
    assert!(msg.contains("beta"), "must name the first broken topic's file; got: {msg}");
    assert!(!msg.contains("delta"), "must stop at the first broken topic; got: {msg}");
}

// --- enumerate_topics_lenient -----------------------------------------------

/// NEW: every depth-1 directory lands in exactly one of the two lists,
/// both in slug order; the broken one carries its file and the parser's
/// diagnostic.
#[test]
fn topics_io_lenient_partitions_healthy_and_broken() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    scaffold_topic(dir.path(), "_errands", TopicState::Active);
    let threads = dir.path().join("__threads__");
    // Unparsable STATUS.md.
    fs::create_dir_all(threads.join("beta")).unwrap();
    fs::write(threads.join("beta").join("STATUS.md"), "---\ntopic: beta\n").unwrap();
    // Directory with no STATUS.md at all, and a cycle dir.
    fs::create_dir_all(threads.join("gamma").join("cycles").join("cycle-001")).unwrap();
    // Neither of these is a topic.
    fs::write(threads.join("notes.txt"), "x").unwrap();
    fs::create_dir_all(threads.join(".hidden")).unwrap();

    let (topics, broken) = enumerate_topics_lenient(dir.path()).unwrap();
    let healthy: Vec<&str> = topics.iter().map(|t| t.slug.as_str()).collect();
    assert_eq!(healthy, vec!["_errands", "alpha"]);
    let broken_slugs: Vec<&str> = broken.iter().map(|b| b.slug.as_str()).collect();
    assert_eq!(broken_slugs, vec!["beta", "gamma"]);

    let beta = &broken[0];
    assert_eq!(beta.status_path, threads.join("beta").join("STATUS.md"));
    assert!(
        beta.error.contains("unterminated YAML frontmatter") && beta.error.contains("STATUS.md"),
        "error must carry the parser's diagnostic; got: {}",
        beta.error
    );
    assert!(beta.is_first_cycle(), "beta has no cycles/ dir");
    let gamma = &broken[1];
    assert!(!gamma.is_first_cycle(), "gamma has cycles/cycle-001");
    assert!(
        matches!(broken.into_iter().next().unwrap().into_error(), TopicsError::StatusParse(_)),
        "a broken topic converts to the strict walk's error"
    );
}

#[test]
fn topics_io_lenient_errors_when_threads_root_missing() {
    let dir = tempdir().unwrap();
    let err = enumerate_topics_lenient(dir.path()).unwrap_err();
    assert!(matches!(err, TopicsError::ThreadsRootMissing { .. }), "got: {err:?}");
}

// --- load_topic -------------------------------------------------------------

/// NEW: `load_topic` builds the same `Topic` the walk does.
#[test]
fn topics_io_load_topic_matches_enumeration() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Paused);
    scaffold_topic(dir.path(), "beta", TopicState::Active);
    let loaded = load_topic(dir.path(), "alpha").unwrap();
    let walked = enumerate_topics(dir.path()).unwrap().into_iter().next().unwrap();
    assert_eq!(loaded, walked);
}

/// NEW: the point of the leaf — a broken sibling is never opened — and
/// the contrapositive, a broken target reports its own file.
#[test]
fn topics_io_load_topic_ignores_broken_sibling_but_reports_broken_target() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let beta = dir.path().join("__threads__").join("beta");
    fs::create_dir_all(&beta).unwrap();
    fs::write(beta.join("STATUS.md"), "no frontmatter here\n").unwrap();

    assert_eq!(load_topic(dir.path(), "alpha").unwrap().slug, "alpha");
    let err = load_topic(dir.path(), "beta").unwrap_err();
    assert!(matches!(err, TopicsError::StatusParse(_)), "got: {err:?}");
    assert!(err.to_string().contains("beta"), "must name the broken file; got: {err}");
}

/// NEW: `_errands` fails `SLUG_PATTERN` (leading underscore) yet is a
/// regular topic, so slug validation must not be a `SLUG_PATTERN` gate.
#[test]
fn topics_io_load_topic_accepts_any_listed_directory_name() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "_errands", TopicState::Active);
    scaffold_topic(dir.path(), "Mixed.Case-1", TopicState::Active);
    assert_eq!(load_topic(dir.path(), "_errands").unwrap().slug, "_errands");
    assert_eq!(load_topic(dir.path(), "Mixed.Case-1").unwrap().slug, "Mixed.Case-1");
}

/// NEW: everything `enumerate_topics` does not list is not found, and a
/// slug that is not one path component is refused before any
/// filesystem access — corrupt decoys outside `__threads__/` must never
/// surface as a STATUS error.
#[test]
fn topics_io_load_topic_not_found_cases_and_no_read_outside_threads() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let threads = dir.path().join("__threads__");
    scaffold_topic(dir.path(), ".hidden", TopicState::Active);
    fs::write(threads.join("notes.txt"), "x").unwrap();
    // Decoys outside `__threads__/`, reachable by a naive `join`.
    fs::create_dir_all(dir.path().join("alpha")).unwrap();
    fs::write(dir.path().join("alpha").join("STATUS.md"), "corrupt\n").unwrap();
    fs::write(dir.path().join("STATUS.md"), "corrupt\n").unwrap();

    for slug in [
        "ghost", ".hidden", "notes.txt", "", ".", "..", "../alpha", "alpha/..", "alpha/",
        "./alpha", "alpha/../alpha", "/", "nul\0byte",
    ] {
        let err = load_topic(dir.path(), slug).unwrap_err();
        assert!(
            matches!(&err, TopicsError::TopicNotFound { slug: s } if s == slug),
            "`{slug:?}` must be TopicNotFound; got: {err:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn topics_io_load_topic_does_not_follow_a_symlinked_directory() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let threads = dir.path().join("__threads__");
    std::os::unix::fs::symlink(threads.join("alpha"), threads.join("linked")).unwrap();
    let walked: Vec<String> =
        enumerate_topics(dir.path()).unwrap().into_iter().map(|t| t.slug).collect();
    assert_eq!(walked, vec!["alpha"], "the walk never listed a symlink");
    assert!(matches!(
        load_topic(dir.path(), "linked").unwrap_err(),
        TopicsError::TopicNotFound { .. }
    ));
}

/// NEW: a slug must equal the directory entry's name byte for byte. On a
/// case-insensitive file system `__threads__/ALPHA` opens `alpha/`, so
/// asking the file system is not a valid lookup. Skips where the file
/// system is case-sensitive (nothing to reach `alpha` with).
#[test]
fn topics_io_load_topic_requires_the_exact_directory_name() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    if !dir.path().join("__threads__").join("ALPHA").is_dir() {
        eprintln!("skipped: case-sensitive file system");
        return;
    }
    for variant in ["ALPHA", "Alpha", "aLPHA"] {
        assert!(
            matches!(
                load_topic(dir.path(), variant).unwrap_err(),
                TopicsError::TopicNotFound { .. }
            ),
            "`{variant}` must not resolve to `alpha`"
        );
    }
    assert_eq!(load_topic(dir.path(), "alpha").unwrap().slug, "alpha");
}

#[test]
fn topics_io_load_topic_errors_when_threads_root_missing() {
    let dir = tempdir().unwrap();
    let err = load_topic(dir.path(), "alpha").unwrap_err();
    assert!(matches!(err, TopicsError::ThreadsRootMissing { .. }), "got: {err:?}");
}

/// Migrated from the removed `shared::find_topic` unit test: an unknown
/// slug keeps its exact `E_NOTFOUND`/4 text.
#[test]
fn topics_io_load_topic_not_found_maps_to_notfound_exit_4() {
    let dir = tempdir().unwrap();
    scaffold_topic(dir.path(), "alpha", TopicState::Active);
    let err: UmbodError = load_topic(dir.path(), "missing").unwrap_err().into();
    assert!(matches!(err, UmbodError::NotFound(_)));
    assert_eq!(err.code(), "E_NOTFOUND");
    assert_eq!(err.exit_code(), 4);
    assert_eq!(err.to_string(), "topic `missing` not found under __threads__/");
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
