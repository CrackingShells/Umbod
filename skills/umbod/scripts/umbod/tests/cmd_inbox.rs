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
//! HEAD-on-main precondition that `run_inbox` enforces — the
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
use umbod::commands::pi::inbox::{resolve_write, run_inbox, InboxWrite};
use umbod::state::{
    classify_signal, SignalClass, SnapshotLoader, StatusFrontmatter,
    TopicState,
};
use umbod::topics::{append_inbox, enumerate_topics};
use umbod::commands::llm::inbox_ack::{entry_digest, split_entries};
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
/// `run_inbox` enforces a HEAD-on-`main` precondition (see the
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

    run_inbox(TOPIC, InboxWrite::AppendNew, "remember to verify the dtype budget", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("inbox --append must succeed");

    let body = read_inbox(dir.path(), TOPIC);
    assert!(
        body.contains("remember to verify the dtype budget"),
        "appended text must show up in INBOX, got: {body}"
    );
}

/// Entry-key index: the key line (`N-NNN`) is its own line *before* the
/// ISO-8601 timestamp — locked shape `N-NNN\n<ts>\n<body>\n\n`. The key
/// participates in the `inbox-ack` digest (it is part of the entry text)
/// while `inbox-ack`'s digest *identifiers* themselves stay SHA-256.
#[test]
fn cmd_inbox_append_writes_key_before_timestamp() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(
        TOPIC,
        InboxWrite::AppendNew,
        "remember to verify the dtype budget",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("inbox --append must succeed");

    let body = read_inbox(dir.path(), TOPIC);
    let mut lines = body.lines();
    let key = lines.next().expect("entry must start with a key line");
    assert_eq!(key, "N-001", "first entry key must be N-001, got: {body}");
    let ts = lines
        .next()
        .expect("key line must be followed by a timestamp line");
    assert!(
        ts.contains('T') && ts.contains('-'),
        "second line must be an ISO-8601 timestamp, got: {ts}"
    );
    assert!(
        body.ends_with("\n\n"),
        "entry block must end with a trailing blank line, got: {body:?}"
    );

    // The key line sits inside the normalized entry text, so the
    // inbox-ack digest covers it (identifiers stay SHA-256 hex).
    let entries = split_entries(&body);
    assert_eq!(entries.len(), 1, "one appended entry, got: {body}");
    assert!(
        entries[0].starts_with("N-001\n"),
        "normalized entry must keep the key line, got: {:?}",
        entries[0]
    );
    let digest = entry_digest(&entries[0]);
    assert_eq!(digest.len(), 64, "digest stays a 64-char hex id");
    let without_key = entries[0]
        .split_once('\n')
        .map_or(entries[0].as_str(), |(_key, rest)| rest);
    assert_ne!(
        digest,
        entry_digest(without_key),
        "key line must participate in the digest"
    );
}

/// Second append mints `max(rank) + 1` from the keys already in the
/// INBOX (one round: keys live only for the life of the current inbox
/// content).
#[test]
fn cmd_inbox_append_second_append_mints_max_plus_one() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(TOPIC, InboxWrite::AppendNew, "first note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("first append");
    run_inbox(TOPIC, InboxWrite::AppendNew, "second note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("second append");

    let body = read_inbox(dir.path(), TOPIC);
    assert!(body.contains("N-001\n"), "first key minted at N-001, got: {body}");
    assert!(body.contains("N-002\n"), "second key minted at max+1 = N-002, got: {body}");

    let entries = split_entries(&body);
    assert_eq!(entries.len(), 2, "two entries, got: {body}");
    assert!(
        entries[0].starts_with("N-001\n"),
        "first entry carries N-001, got: {:?}",
        entries[0]
    );
    assert!(
        entries[1].starts_with("N-002\n"),
        "second entry carries N-002, got: {:?}",
        entries[1]
    );
}

#[test]
fn cmd_inbox_append_with_re_cycle_emits_line_anchored_marker() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(TOPIC, InboxWrite::AppendNew, "looks good", Some(1), dir.path(), OutputMode::Human, &ColorConfig::disabled())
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

    run_inbox(TOPIC, InboxWrite::AppendNew, "PI feedback on cycle 1", Some(1), dir.path(), OutputMode::Human, &ColorConfig::disabled())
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

    let err = run_inbox("ghost", InboxWrite::AppendNew, "won't land", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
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

    let err = run_inbox(TOPIC, InboxWrite::AppendNew, "text", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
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

    run_inbox(TOPIC, InboxWrite::AppendNew, "first note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_inbox(TOPIC, InboxWrite::AppendNew, "second note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();
    run_inbox(TOPIC, InboxWrite::AppendNew, "third note", Some(2), dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    let body = read_inbox(dir.path(), TOPIC);
    let pos_first = body.find("first note").expect("first present");
    let pos_second = body.find("second note").expect("second present");
    let pos_third = body.find("third note").expect("third present");
    assert!(pos_first < pos_second && pos_second < pos_third, "order preserved");
    // The third entry has the re-cycle marker on its own line.
    assert!(body.contains("\nre: cycle-002 third note\n"));
}

// ---------------------------------------------------------------------------
// --overwrite / targeted --append / --id edit surface
// ---------------------------------------------------------------------------

use umbod::topics::parse_inbox_entries;

#[test]
fn cmd_inbox_append_new_mints_keyed_entry_when_id_omitted() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(TOPIC, InboxWrite::AppendNew, "first msg", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("first append must succeed");
    run_inbox(TOPIC, InboxWrite::AppendNew, "second msg", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("second append must succeed");

    let body = read_inbox(dir.path(), TOPIC);
    let entries = parse_inbox_entries(&body);
    assert_eq!(entries.len(), 2, "two keyed entries expected, got: {body}");
    assert_eq!(entries[0].key, "N-001", "first entry key/mint, got: {body}");
    assert_eq!(entries[1].key, "N-002", "second entry key is max+1, got: {body}");
    assert!(entries[0].body.contains("first msg"), "first body preserved");
    assert!(entries[1].body.contains("second msg"), "second body preserved");
    assert!(!entries[0].timestamp.is_empty(), "timestamp stays intact");
}

#[test]
fn cmd_inbox_overwrite_replaces_one_entry_body_keeps_key_and_timestamp() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(TOPIC, InboxWrite::AppendNew, "keep me intact", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed 1");
    run_inbox(TOPIC, InboxWrite::AppendNew, "edit me next", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed 2");
    run_inbox(TOPIC, InboxWrite::AppendNew, "also intact", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed 3");

    let before = read_inbox(dir.path(), TOPIC);
    let ts2 = parse_inbox_entries(&before)[1].timestamp.clone();

    run_inbox(
        TOPIC,
        InboxWrite::Overwrite { id: "N-002".to_owned() },
        "replaced body",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("overwrite --id must succeed");

    let after = read_inbox(dir.path(), TOPIC);
    let entries = parse_inbox_entries(&after);
    assert_eq!(entries.len(), 3, "exactly one entry edited, got: {after}");

    // Entry 1 unchanged
    assert_eq!(entries[0].key, "N-001");
    assert!(entries[0].body.contains("keep me intact"), "entry 1 body untouched, got: {after}");

    // Entry 2:
    assert_eq!(entries[1].key, "N-002", "key stays intact");
    assert_eq!(entries[1].timestamp, ts2, "timestamp must stay intact");
    assert_eq!(
        entries[1].body, "replaced body",
        "body replaced (not concatenated), got: {:?}",
        entries[1].body
    );
    assert!(!entries[1].body.contains("edit me next"), "old body gone, got: {after}");

    // Entry 3 unchanged
    assert_eq!(entries[2].key, "N-003");
    assert!(entries[2].body.contains("also intact"), "entry 3 body untouched, got: {after}");
}

#[test]
fn cmd_inbox_targeted_append_concatenates_onto_one_entry_body() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(TOPIC, InboxWrite::AppendNew, "orbit note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed 1");
    run_inbox(TOPIC, InboxWrite::AppendNew, "second note", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed 2");

    let before = read_inbox(dir.path(), TOPIC);
    let ts1 = parse_inbox_entries(&before)[0].timestamp.clone();

    run_inbox(
        TOPIC,
        InboxWrite::AppendTo { id: "N-001".to_owned() },
        "appended sentence",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("targeted append --id must succeed");

    let after = read_inbox(dir.path(), TOPIC);
    let entries = parse_inbox_entries(&after);
    assert_eq!(entries.len(), 2, "append-without-id still mints a NEW entry only when absent",);

    // Entry 1: concatenated
    assert_eq!(entries[0].key, "N-001", "key stays intact");
    assert_eq!(entries[0].timestamp, ts1, "timestamp stays intact");
    assert!(entries[0].body.contains("orbit note"), "original body prefix kept, got: {:?}", entries[0].body);
    assert!(entries[0].body.contains("appended sentence"), "new text concatenated, got: {:?}", entries[0].body);

    // Entry 2: untouched, no extra entry added
    assert_eq!(entries[1].key, "N-002");
    assert!(entries[1].body.contains("second note"), "other entry untouched, got: {after}");
}

#[test]
fn cmd_inbox_unknown_id_errors_by_name() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_inbox(TOPIC, InboxWrite::AppendNew, "seed", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed");

    let before = read_inbox(dir.path(), TOPIC);

    let err = run_inbox(
        TOPIC,
        InboxWrite::Overwrite { id: "N-999".to_owned() },
        "nope",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("unknown --id must error");

    let msg = err.to_string();
    assert!(
        msg.contains("N-999"),
        "error must name the key, got: {msg}"
    );

    let after = read_inbox(dir.path(), TOPIC);
    assert_eq!(before, after, "infile untouched when --id is unknown");
}

#[test]
fn cmd_inbox_unknown_id_append_errors_by_name() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_inbox(TOPIC, InboxWrite::AppendNew, "seed", None, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("seed");

    let err = run_inbox(
        TOPIC,
        InboxWrite::AppendTo { id: "N-42".to_owned() },
        "x",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("unknown --id must error");
    assert!(err.to_string().contains("N-42"), "err must name key: {err}");
}

#[test]
fn cmd_inbox_resolve_write_initial_modes() {
    // Plain --append (no --id) => append new keyed entry
    assert_eq!(
        resolve_write(Some("n"), None, None).unwrap(),
        InboxWrite::AppendNew
    );
    // --append + --id => targeted append
    assert_eq!(
        resolve_write(Some("n"), None, Some("N-3")).unwrap(),
        InboxWrite::AppendTo { id: "N-003".to_owned() }
    );
    // --overwrite + --id => targeted overwrite
    assert_eq!(
        resolve_write(None, Some("n"), Some("N-002")).unwrap(),
        InboxWrite::Overwrite { id: "N-002".to_owned() }
    );
}

#[test]
fn cmd_inbox_cli_one_letter_short_flags() {
    use clap::Parser;
    use umbod::cli::{Cli, Command};

    // --topic is -t, --id is -i (homogenized with questions/answer).
    let cli = Cli::try_parse_from([
        "umbod", "inbox", "--topic", "alpha", "--append", "hello", "--id", "N-001",
    ])
    .expect("long flags parse");
    match cli.command {
        Command::Inbox { topic_flag: Some(t), id: Some(i), append: Some(a), .. } => {
            assert_eq!(t, "alpha");
            assert_eq!(i, "N-001");
            assert_eq!(a, "hello");
        }
        other => panic!("expected Inbox with topic/id/append, got {other:?}"),
    }

    let cli = Cli::try_parse_from([
        "umbod", "inbox", "-t", "beta", "-i", "N-002", "--append", "x",
    ])
    .expect("short flags parse");
    match cli.command {
        Command::Inbox { topic_flag: Some(t), id: Some(i), append: Some(a), .. } => {
            assert_eq!(t, "beta");
            assert_eq!(i, "N-002");
            assert_eq!(a, "x");
        }
        other => panic!("expected Inbox with -t/-i flags, got {other:?}"),
    }

    // --overwrite short -a is reserved for --append; --id accepted with it.
    let cli = Cli::try_parse_from([
        "umbod", "inbox", "-t", "g", "-i", "N-003", "--overwrite", "y",
    ])
    .expect("--overwrite --id parse");
    match cli.command {
        Command::Inbox { topic_flag: Some(t), id: Some(i), overwrite: Some(w), append: None, .. } => {
            assert_eq!(t, "g");
            assert_eq!(i, "N-003");
            assert_eq!(w, "y");
        }
        other => panic!("expected Inbox with --overwrite, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Body-text key collision (outcome-boundary rule, lead design amendment)
// ---------------------------------------------------------------------------

/// Regression: a body line that looks like `N-<digits>` is body text,
/// never an entry boundary and never a mint input.
///
/// Reproduces the reviewer's binary repro: body `N-7` must not (a) be
/// parsed as a phantom entry, (b) make the next mint go to `N-008`
/// instead of `N-003`, or (c) cause a later targeted edit of a
/// *different* entry to rewrite a neighbour's body away.
#[test]
fn cmd_inbox_body_contains_n7_does_not_steal_boundary_or_inflate_mint() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    // N-001, N-002, N-003 in order; N-002's body is the collision token.
    for msg in ["keep me intact", "N-7", "also intact"] {
        run_inbox(
            TOPIC,
            InboxWrite::AppendNew,
            msg,
            None,
            dir.path(),
            OutputMode::Human,
            &ColorConfig::disabled(),
        )
        .expect("append must succeed");
    }

    let after_appends = read_inbox(dir.path(), TOPIC);
    let entries = parse_inbox_entries(&after_appends);
    assert_eq!(
        entries.len(),
        3,
        "body `N-7` must not split or steal an entry boundary: {after_appends}"
    );
    assert_eq!(
        entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
        vec!["N-001", "N-002", "N-003"],
        "keys mint max+1 over TRUE headers only (not body `N-7`): {after_appends}"
    );
    assert!(
        entries[1].body.contains("N-7"),
        "body text `N-7` must survive verbatim: {:?}",
        entries[1].body
    );

    // A fourth append must mint N-004, not anything derived from `N-7`.
    run_inbox(
        TOPIC,
        InboxWrite::AppendNew,
        "fourth",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("fourth append");
    let after_fourth = read_inbox(dir.path(), TOPIC);
    let entries4 = parse_inbox_entries(&after_fourth);
    assert_eq!(entries4.len(), 4, "still four entries, got: {after_fourth}");
    assert_eq!(
        entries4[3].key, "N-004",
        "mint must ignore body `N-7`, got: {after_fourth}"
    );

    // Targeted edit of N-003 must rewrite ONLY N-003; N-001/N-002 intact
    // (in particular N-002's `N-7` body is not eaten).
    run_inbox(
        TOPIC,
        InboxWrite::Overwrite {
            id: "N-003".to_owned(),
        },
        "only this",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("targeted overwrite");

    let final_text = read_inbox(dir.path(), TOPIC);
    let final_entries = parse_inbox_entries(&final_text);
    assert_eq!(
        final_entries.len(),
        4,
        "targeted edit must not split/merge neighbours: {final_text}"
    );
    assert!(
        final_entries[0].body.contains("keep me intact"),
        "N-001 body untouched: {final_text}"
    );
    assert!(
        final_entries[1].body.contains("N-7"),
        "N-002 body (`N-7`) untouched: {final_text}"
    );
    assert_eq!(final_entries[2].body, "only this", "N-003 body replaced");
    assert!(
        final_entries[3].body.contains("fourth"),
        "N-004 body untouched: {final_text}"
    );
}

// ---------------------------------------------------------------------------
// Body with interior blank line (reviewer finding #5)
// ---------------------------------------------------------------------------

/// Regression: a body with an interior blank line is free text and must
/// not be truncated when a *different* entry is edited (reviewer finding
/// #5 sub-failure A). `build_entry` writes multi-paragraph bodies
/// verbatim; the parser must keep every paragraph of a non-targeted
/// entry across a targeted rewrite.
#[test]
fn cmd_inbox_body_with_blank_line_survives_edit_of_other_entry() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_inbox(
        TOPIC,
        InboxWrite::AppendNew,
        "para-one\n\npara-two",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("seed multi-paragraph entry");
    run_inbox(
        TOPIC,
        InboxWrite::AppendNew,
        "second entry",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("seed second entry");

    let before = read_inbox(dir.path(), TOPIC);
    let ts1 = parse_inbox_entries(&before)[0].timestamp.clone();

    run_inbox(
        TOPIC,
        InboxWrite::Overwrite {
            id: "N-002".to_owned(),
        },
        "just this",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("targeted overwrite of N-002");

    let after = read_inbox(dir.path(), TOPIC);
    let entries = parse_inbox_entries(&after);
    assert_eq!(entries.len(), 2, "still exactly two entries: {after}");
    assert_eq!(entries[0].key, "N-001", "N-001 key intact: {after}");
    assert_eq!(entries[0].timestamp, ts1, "N-001 timestamp intact: {after}");
    assert!(
        entries[0].body.contains("para-one") && entries[0].body.contains("para-two"),
        "N-001 body must keep BOTH paragraphs across a N-002 edit: {:?}",
        entries[0].body
    );
    assert!(
        entries[0].body.contains("para-one\n\npara-two"),
        "interior blank line preserved: {:?}",
        entries[0].body
    );
    assert_eq!(entries[1].body, "just this", "N-002 body replaced");
}

// ---------------------------------------------------------------------------
// Exit-code taxonomy on the real binary (E_ARGUMENT / E_NOTFOUND)
// ---------------------------------------------------------------------------

/// Spawn the real binary and return `(exit_code, stderr)`.
fn spawn_inbox(root: &Path, args: &[&str]) -> (i32, String) {
    let out = std::process::Command::new(common::umbod_bin())
        .args(args)
        .current_dir(root)
        .output()
        .expect("spawn umbod");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

/// Unknown `--id` must surface `E_NOTFOUND` / exit 4 on the real binary
/// (not fall back to `E_INTERNAL` / 15 through the dyn-error path).
#[test]
fn cmd_inbox_unknown_id_exit_code_is_not_found() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_inbox(
        TOPIC,
        InboxWrite::AppendNew,
        "seed",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let (code, stderr) = spawn_inbox(
        dir.path(),
        &["inbox", TOPIC, "--append", "x", "--id", "N-999"],
    );
    assert_eq!(code, 4, "unknown --id must exit 4 (E_NOTFOUND), got {code}; stderr={stderr}");
    assert!(
        stderr.contains("E_NOTFOUND"),
        "stderr must carry E_NOTFOUND, got: {stderr}"
    );
    assert!(
        stderr.contains("N-999"),
        "stderr must name the key, got: {stderr}"
    );
}

/// Missing topic must surface `E_ARGUMENT` / exit 8 on the real binary.
#[test]
fn cmd_inbox_missing_topic_exit_code_is_argument() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let (code, stderr) = spawn_inbox(dir.path(), &["inbox", "--append", "x"]);
    assert_eq!(code, 8, "missing topic must exit 8 (E_ARGUMENT), got {code}; stderr={stderr}");
    assert!(
        stderr.contains("E_ARGUMENT"),
        "stderr must carry E_ARGUMENT, got: {stderr}"
    );
}
