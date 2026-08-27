//! Integration tests for `umbod inbox <topic> --append <text>`.
//!
//! Tests cover:
//! - basic append populates `INBOX.md` with the timestamp + body
//!   shape;
//! - `--re-cycle N` produces a line that the auto-flip
//!   `InboxReCycle` classifier picks up;
//! - concurrent appends from two threads do not interleave (i.e. the
//!   `flock` in [`umbod::topics::append_inbox`] holds);
//! - unknown topic surfaces a clear diagnostic.
//!
//! Each test scaffolds a synthetic `__threads__/<slug>/` layout inside
//! a `tempfile::tempdir()` and `git init`s the directory with one
//! commit on `main`. The git init exists solely to satisfy the
//! HEAD-on-main precondition that `run_inbox_append` enforces — the
//! handler still does no commit work of its own.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::inbox::run_inbox_append;
use umbod::state::{
    classify_signal, SignalClass, SnapshotLoader, StatusFrontmatter,
    TopicState,
};
use umbod::topics::{append_inbox, enumerate_topics};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

#[derive(Default)]
struct EmptySnapshots;

impl SnapshotLoader for EmptySnapshots {
    fn load_snapshot(&self, _topic: &str, _cycle: u32) -> anyhow::Result<HashMap<String, Vec<u8>>> {
        Ok(HashMap::new())
    }
}

/// Initialise a fresh git repository with one `main`-branch commit.
///
/// `run_inbox_append` enforces a HEAD-on-`main` precondition (see the
/// `pi_branch_alignment` leaf), so each test needs a real repo. We
/// commit a synthetic README so `repo.head()` resolves; the inbox
/// handler itself does no git writes.
fn init_repo_on_main(dir: &Path) {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }
    let current_name: Option<String> = {
        let head = repo.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let mut branch = repo.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
}

/// Lay out a synthetic topic plus a `cycles/cycle-001/` directory so
/// `classify_signal`'s `last_cycle_number` lookup resolves. Also
/// initialises a `main`-tracking git repo at `root` so the inbox
/// handler's HEAD-on-main precondition holds.
/// NOT moved to `tests/common`: this copy additionally calls
/// `init_repo_on_main(root)` -- a real behavioural divergence from the
/// other 7 `make_topic` copies, not just cosmetic. The family as a
/// whole is not byte-identical (seed content differs across call
/// sites), so it stays put -- see `cmd_ack.rs`'s copy for the one pair
/// that IS byte-identical.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    init_repo_on_main(root);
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

fn read_inbox(root: &Path, slug: &str) -> String {
    fs::read_to_string(root.join("__threads__").join(slug).join("INBOX.md")).unwrap()
}

#[test]
fn cmd_inbox_append_writes_text_to_inbox() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox_append(TOPIC, "remember to verify the dtype budget", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("inbox --append must succeed");

    let body = read_inbox(dir.path(), TOPIC);
    assert!(
        body.contains("remember to verify the dtype budget"),
        "appended text must show up in INBOX, got: {body}"
    );
}

#[test]
fn cmd_inbox_append_with_re_cycle_emits_line_anchored_marker() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox_append(TOPIC, "looks good", Some(1), dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("inbox --append --re-cycle must succeed");

    let body = read_inbox(dir.path(), TOPIC);
    // The marker must sit at the start of a line so the classifier
    // regex `^re:\s*cycle-(\d+)` matches it.
    assert!(
        body.contains("\nre: cycle-001 looks good\n"),
        "expected line-anchored re-cycle marker, got: {body}"
    );
}

#[test]
fn cmd_inbox_append_re_cycle_detected_as_inbox_re_cycle_signal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::NeedsPiReview));

    run_inbox_append(TOPIC, "PI feedback on cycle 1", Some(1), dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("inbox --append --re-cycle must succeed");

    let topic_root = dir.path().join("__threads__").join(TOPIC);
    let snaps = EmptySnapshots;
    let signal = classify_signal(&topic_root, TOPIC, &snaps).expect("classify");
    assert_eq!(signal, SignalClass::InboxReCycle { cycle: 1 });
}

#[test]
fn cmd_inbox_append_unknown_topic_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let err = run_inbox_append("ghost", "won't land", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("unknown topic must error");
    // v0.9.2 shared_read_errors leaf: the private topic lookup used a
    // bare `anyhow!(...)` for an unknown slug, falling through to
    // E_INTERNAL/15 instead of E_NOTFOUND/4.
    common::expect_not_found(&err);
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
    assert!(
        msg.contains("not found") || msg.contains("__threads__"),
        "expected not-found diagnostic, got: {msg}"
    );
}

/// v0.9.2 shared_read_errors leaf: `enumerate_topics` used to be
/// discarded behind a bare `.with_context(...)?`, so a missing
/// `__threads__/` fell through to E_INTERNAL/15 instead of E_NOTFOUND/4.
#[test]
fn cmd_inbox_append_enumerate_topics_missing_threads_dir_is_not_found() {
    let dir = tempdir().unwrap();
    // Real repo on `main`, satisfying the branch-alignment gate, but no
    // `__threads__/` directory at all.
    init_repo_on_main(dir.path());

    let err = run_inbox_append(TOPIC, "text", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("missing __threads__ must error");
    common::expect_not_found(&err);
}

#[test]
fn cmd_inbox_append_two_appends_serialise_under_flock() {
    // Two concurrent threads each append 50 entries via
    // `topics::append_inbox`. After both join, the resulting INBOX
    // must contain every line from both threads (no dropped entries)
    // and no two markers may share a line (no interleaved bytes).

    let dir = Arc::new(tempdir().unwrap());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).expect("enumerate");
    let topic = topics
        .into_iter()
        .find(|t| t.slug == TOPIC)
        .expect("topic resolved");
    let topic = Arc::new(topic);

    let n = 50usize;
    let writers = ["alpha-thread", "beta-thread"];
    let mut handles = Vec::new();
    for label in writers {
        let topic = Arc::clone(&topic);
        handles.push(thread::spawn(move || {
            for i in 0..n {
                let entry = format!("[{label}] entry-{i:03}\n");
                append_inbox(&topic, &entry).expect("append");
            }
        }));
    }
    for h in handles {
        h.join().expect("thread join");
    }

    let body = read_inbox(dir.path(), TOPIC);
    // Every entry from both threads must be present exactly once.
    for label in writers {
        for i in 0..n {
            let needle = format!("[{label}] entry-{i:03}");
            let count = body.matches(&needle).count();
            assert_eq!(
                count, 1,
                "expected exactly one occurrence of {needle}, got {count}; \
                 body length = {len}",
                len = body.len()
            );
        }
    }

    // No line may carry markers from both threads (a sign of interleaved bytes).
    for line in body.lines() {
        let has_alpha = line.contains("[alpha-thread]");
        let has_beta = line.contains("[beta-thread]");
        assert!(
            !(has_alpha && has_beta),
            "a single line carries both markers — flock did not hold: {line}"
        );
    }
}

#[test]
fn cmd_inbox_append_multiple_entries_preserve_order_within_thread() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox_append(TOPIC, "first note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_inbox_append(TOPIC, "second note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_inbox_append(TOPIC, "third note", Some(2), dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    let body = read_inbox(dir.path(), TOPIC);
    let pos_first = body.find("first note").expect("first present");
    let pos_second = body.find("second note").expect("second present");
    let pos_third = body.find("third note").expect("third present");
    assert!(pos_first < pos_second && pos_second < pos_third, "order preserved");
    // The third entry has the re-cycle marker on its own line.
    assert!(body.contains("\nre: cycle-002 third note\n"));
}
