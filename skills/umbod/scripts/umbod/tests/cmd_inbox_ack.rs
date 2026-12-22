//! Integration tests for `umbod inbox-ack <topic> --items i1,i2,...`.
//!
//! Tests cover:
//! - item resolution (rows): stale SHA and unknown key refused with INBOX
//!   untouched; SHA plus key, both names of one entry, and a legacy
//!   unkeyed block by SHA archived exactly once;
//! - concurrent append during ack: several threads calling
//!   `inbox::append_new` while an ack runs block on the shared lock; over
//!   20 fresh topics every entry appears exactly once across INBOX +
//!   archive;
//! - atomic replacement: an ack that keeps entries swaps INBOX.md by
//!   rename (new inode, byte-exact kept entries), never truncates it;
//! - multi-pass ack within one cycle appends to the archive rather
//!   than overwriting it;
//! - argv parsing: `--items` accepts both space-separated and
//!   comma-separated multi-value forms.
//!
//! The handler does no git work, so each test runs against a plain
//! `tempfile::tempdir()` with a synthetic `__threads__/<slug>/` layout
//! plus a pre-created `cycles/cycle-001/` so the archive target is
//! deterministic.

mod common;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;

use clap::Parser;
use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{Cli, Command, OutputMode};
use umbod::commands::llm::inbox_ack::{build_inbox_entry_views, run_inbox_ack};
use umbod::state::{StatusFrontmatter, TopicState};
use umbod::inbox;
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` plus a
/// `cycles/cycle-001/` so `latest_cycle` resolves the archive target
/// deterministically.
/// NOT moved to `tests/common`: differs from the other `make_topic`
/// copies only in `INBOX.md` seed content (`""` here vs `"# Inbox\n"`
/// elsewhere) -- small but real, so the family as a whole stays put.
/// See `cmd_ack.rs`'s copy for the one pair that IS byte-identical.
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

/// One row of [`cmd_inbox_ack_resolves_items_against_live_entries`].
#[derive(Clone, Copy, Debug)]
enum Row {
    /// A SHA read before `inbox::edit(Add)` changed its entry is refused.
    StaleSha,
    /// A key no live entry carries is refused.
    UnknownKey,
    /// A valid SHA plus an unknown key: the whole ack is refused.
    PartlyMatching,
    /// One entry by SHA, another by (unpadded) key: both archived.
    ShaAndKey,
    /// One entry named by both its SHA and its key: archived once.
    ShaAndKeyOfSameEntry,
    /// A legacy unkeyed block, by SHA.
    LegacySha,
}

/// G7: `inbox-ack` archives exactly what was named. Ids come from
/// `build_inbox_entry_views`, the function `umbod show` uses, so show/ack
/// agreement is guarded too. Live entries after the fixture: `N-002`,
/// `N-003`, `N-004` (positions 0..3, so a key is never its position + 1)
/// and one legacy unkeyed block.
#[test]
fn cmd_inbox_ack_resolves_items_against_live_entries() {
    for row in [
        Row::StaleSha,
        Row::UnknownKey,
        Row::PartlyMatching,
        Row::ShaAndKey,
        Row::ShaAndKeyOfSameEntry,
        Row::LegacySha,
    ] {
        let dir = tempdir().unwrap();
        make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
        let topics = enumerate_topics(dir.path()).unwrap();
        let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

        for body in ["gone", "alpha body", "beta body", "gamma body"] {
            inbox::append_new(&topic, body, None).unwrap();
        }
        inbox::edit(&topic, "N-1", inbox::Edit::Remove).unwrap();
        let mut raw = read_inbox(dir.path(), TOPIC);
        raw.push_str("legacy body, no key\n\n");
        fs::write(&topic.inbox_path, raw).unwrap();

        let views = build_inbox_entry_views(&read_inbox(dir.path(), TOPIC));
        assert_eq!(views.len(), 4, "{row:?}: fixture, got {views:?}");
        let key = |i: usize| views[i].key.clone().expect("keyed entry");
        assert!(views[3].key.is_none(), "{row:?}: legacy block is unkeyed");
        let sha = |i: usize| views[i].id.clone();

        // (items, entries that must be archived, expect refusal)
        let (items, archived, refused): (Vec<String>, Vec<&str>, bool) = match row {
            Row::StaleSha => {
                inbox::edit(&topic, "N-002", inbox::Edit::Add { text: "late addition".into() })
                    .unwrap();
                (vec![sha(0)], vec![], true)
            }
            Row::UnknownKey => (vec!["N-99".into()], vec![], true),
            Row::PartlyMatching => (vec![sha(0), "N-99".into()], vec![], true),
            // `N-4` is the unpadded spelling of the third entry's key.
            Row::ShaAndKey => (vec![sha(0), "N-4".into()], vec!["alpha body", "gamma body"], false),
            Row::ShaAndKeyOfSameEntry => (vec![sha(1), key(1)], vec!["beta body"], false),
            Row::LegacySha => (vec![sha(3)], vec!["legacy body"], false),
        };
        let before = read_inbox(dir.path(), TOPIC);

        let res = run_inbox_ack(TOPIC, &items, dir.path(), OutputMode::Human, &ColorConfig::disabled());
        let after = read_inbox(dir.path(), TOPIC);
        let archive = read_archive(dir.path(), TOPIC, 1);

        if refused {
            let err = res.expect_err("unmatched item must refuse");
            common::expect_not_found(&err);
            let chain = format!("{err:#}");
            assert!(
                chain.contains(items.last().unwrap())
                    && chain.contains("did not match any current entry")
                    && chain.contains("INBOX.md was not modified"),
                "{row:?}: facts missing from: {chain}"
            );
            assert!(!chain.contains("Re-read"), "{row:?}: must not prescribe a step: {chain}");
            assert_eq!(before, after, "{row:?}: INBOX must be unchanged on refusal");
            assert!(archive.is_empty(), "{row:?}: no archive on refusal, got: {archive}");
            continue;
        }
        res.unwrap_or_else(|e| panic!("{row:?}: ack must succeed: {e:#}"));
        for text in &archived {
            assert_eq!(archive.matches(text).count(), 1, "{row:?}: `{text}` archived once: {archive}");
        }
        let kept: Vec<String> = inbox::parse(&after).entries.into_iter().map(|e| e.block).collect();
        assert_eq!(kept.len(), 4 - archived.len(), "{row:?}: kept entries: {kept:?}");
        for text in ["alpha body", "beta body", "gamma body", "legacy body"] {
            let is_kept = kept.iter().any(|b| b.contains(text));
            assert_eq!(is_kept, !archived.contains(&text), "{row:?}: `{text}` kept={is_kept}");
            assert_eq!(archive.contains(text), archived.contains(&text), "{row:?}: `{text}` archive");
        }
    }
}

/// Number of independent race iterations the concurrency test runs.
/// One lucky interleaving proves nothing; 20 fresh topics in a row
/// make a lock that does not cover every INBOX writer show up.
const RACE_ITERATIONS: usize = 20;
/// Appender threads racing the single ack in each iteration.
const APPENDER_THREADS: usize = 4;
/// Entries each appender thread writes.
const APPENDS_PER_THREAD: usize = 6;

/// STRENGTHENED (was: one iteration, one appender, `contains` checks
/// only): `APPENDER_THREADS` appenders race one ack over
/// `RACE_ITERATIONS` fresh topics, and every entry ever written must
/// appear EXACTLY ONCE across INBOX.md plus the archive.
///
/// This is the test that pins "one lock covers every INBOX writer":
/// if the ack replaced INBOX.md by rename while appenders still
/// blocked on the old inode's flock, an appender would wake and write
/// into an unlinked file and its entry would be missing here.
#[test]
fn cmd_inbox_ack_concurrent_append_survives_under_flock() {
    for iteration in 0..RACE_ITERATIONS {
        let dir = Arc::new(tempdir().unwrap());
        make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
        let topics = enumerate_topics(dir.path()).unwrap();
        let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

        inbox::append_new(&topic, "pre-A body", None).unwrap();
        inbox::append_new(&topic, "pre-B body", None).unwrap();
        inbox::append_new(&topic, "pre-C body", None).unwrap();

        let inbox = read_inbox(dir.path(), TOPIC);
        let entries = inbox::parse(&inbox).entries;
        let h_a = entries[0].digest.clone();
        let h_b = entries[1].digest.clone();

        // One barrier party per appender plus the acker.
        let barrier = Arc::new(Barrier::new(APPENDER_THREADS + 1));

        let dir_a = Arc::clone(&dir);
        let bar_a = Arc::clone(&barrier);
        let acker = thread::spawn(move || {
            bar_a.wait();
            run_inbox_ack(
                TOPIC,
                &[h_a, h_b],
                dir_a.path(),
                OutputMode::Human,
                &ColorConfig::disabled(),
            )
            .expect("ack ok");
        });
        let appenders: Vec<_> = (0..APPENDER_THREADS)
            .map(|t| {
                let topic_t = topic.clone();
                let bar_t = Arc::clone(&barrier);
                thread::spawn(move || {
                    bar_t.wait();
                    for i in 0..APPENDS_PER_THREAD {
                        let text = format!("late body <{t}:{i}>");
                        inbox::append_new(&topic_t, &text, None).expect("append ok");
                    }
                })
            })
            .collect();

        acker.join().expect("ack thread");
        for a in appenders {
            a.join().expect("append thread");
        }

        let after = read_inbox(dir.path(), TOPIC);
        let archive = read_archive(dir.path(), TOPIC, 1);

        // Every late entry appears exactly once across INBOX + archive.
        // (Only pre-existing entries can be archived, so late entries
        // must be in INBOX.)
        for t in 0..APPENDER_THREADS {
            for i in 0..APPENDS_PER_THREAD {
                let marker = format!("late body <{t}:{i}>");
                let n_inbox = after.matches(&marker).count();
                let n_archive = archive.matches(&marker).count();
                assert_eq!(
                    (n_inbox, n_archive),
                    (1, 0),
                    "iteration {iteration}: late entry <{t}:{i}> must be in INBOX exactly once \
                     and never archived (concurrent append lost or duplicated); \
                     INBOX: {after}\narchive: {archive}"
                );
            }
        }
        // Pre-existing entries: acked A and B archived once, gone from
        // INBOX; unacked C kept once, never archived.
        for (marker, in_inbox, in_archive) in [
            ("pre-A body", 0, 1),
            ("pre-B body", 0, 1),
            ("pre-C body", 1, 0),
        ] {
            assert_eq!(
                (after.matches(marker).count(), archive.matches(marker).count()),
                (in_inbox, in_archive),
                "iteration {iteration}: `{marker}` expected (inbox, archive) = \
                 ({in_inbox}, {in_archive}); INBOX: {after}\narchive: {archive}"
            );
        }
    }
}

/// NEW: an ack that keeps entries replaces INBOX.md by rename, so a
/// crash mid-ack can never leave a truncated INBOX. The rename shows
/// up as a new inode; an in-place `set_len(0)` rewrite keeps it.
#[test]
fn cmd_inbox_ack_replaces_inbox_atomically() {
    use std::os::unix::fs::MetadataExt as _;

    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    inbox::append_new(&topic, "first entry", None).unwrap();
    inbox::append_new(&topic, "second entry", None).unwrap();
    inbox::append_new(&topic, "third entry", None).unwrap();

    let inbox_path = dir.path().join("__threads__").join(TOPIC).join("INBOX.md");
    let ino_before = fs::metadata(&inbox_path).unwrap().ino();
    let before = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
    let h_first = before[0].digest.clone();

    run_inbox_ack(
        TOPIC,
        &[h_first],
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("inbox-ack must succeed");

    let ino_after = fs::metadata(&inbox_path).unwrap().ino();
    assert_ne!(
        ino_before, ino_after,
        "INBOX.md must be replaced by rename (new inode), not truncated in place"
    );
    assert_eq!(
        read_inbox(dir.path(), TOPIC),
        format!("{}\n\n{}\n\n", before[1].block, before[2].block),
        "kept entries must be byte-exact"
    );
    // No temp file left behind by the replacement.
    assert!(
        !inbox_path.with_file_name(".INBOX.md.tmp").exists(),
        "temp file must be renamed away"
    );
}

#[test]
fn cmd_inbox_ack_multi_pass_within_cycle_appends_to_archive() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    inbox::append_new(&topic, "batch-1 entry", None).unwrap();
    inbox::append_new(&topic, "batch-2 entry", None).unwrap();

    // First pass: ack batch-1.
    let entries = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
    let h1 = entries[0].digest.clone();
    run_inbox_ack(TOPIC, &[h1], dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    // Second pass: ack batch-2. Archive must now contain BOTH entries.
    let entries = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
    assert_eq!(entries.len(), 1, "only batch-2 left after first ack");
    let h2 = entries[0].digest.clone();
    run_inbox_ack(TOPIC, &[h2], dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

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
    let final_entries = inbox::parse(&final_inbox).entries;
    assert!(
        final_entries.is_empty(),
        "INBOX empty after both passes, got entries: {final_entries:?}"
    );
}

#[test]
fn cmd_inbox_ack_unknown_topic_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let bogus = "0".repeat(64);
    let err = run_inbox_ack("ghost", &[bogus], dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("unknown topic must error");
    // v0.9.2 shared_read_errors leaf: the private topic lookup used a
    // bare `anyhow!(...)` for an unknown slug, falling through to
    // E_INTERNAL/15 instead of E_NOTFOUND/4.
    common::expect_not_found(&err);
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
}

/// v0.9.2 shared_read_errors leaf: `enumerate_topics` used to be
/// discarded behind a bare `.with_context(...)?`, so a missing
/// `__threads__/` fell through to E_INTERNAL/15 instead of E_NOTFOUND/4.
#[test]
fn cmd_inbox_ack_enumerate_topics_missing_threads_dir_is_not_found() {
    let dir = tempdir().unwrap();
    // No `__threads__/` at all.
    let err = run_inbox_ack(TOPIC, &[], dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("missing __threads__ must error");
    common::expect_not_found(&err);
}

#[test]
fn cmd_inbox_ack_empty_items_is_noop() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    inbox::append_new(&topic, "untouched", None).unwrap();
    let before = read_inbox(dir.path(), TOPIC);

    run_inbox_ack(TOPIC, &[], dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("empty ack succeeds");

    let after = read_inbox(dir.path(), TOPIC);
    assert_eq!(before, after, "INBOX unchanged on empty items");
    let archive = read_archive(dir.path(), TOPIC, 1);
    assert!(archive.is_empty(), "no archive on empty items");
}

// --- audit-trail commit (acked > 0 path) ------------------------------------

/// Lay out a synthetic topic inside a real git repository and commit
/// the topic dir on `main` so HEAD has a tree the inbox-ack scratch
/// index can seed from.
fn make_topic_in_repo(root: &Path, slug: &str, fm: &StatusFrontmatter) -> Repository {
    let repo = Repository::init(root).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    make_topic(root, slug, fm);

    // Stage and commit the topic scaffold so HEAD exists. We add only
    // the topic dir; no .gitignore / README needed.
    let mut idx = repo.index().expect("index");
    let topic_rel = Path::new("__threads__").join(slug);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        idx.add_path(&topic_rel.join(name)).unwrap();
    }
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    {
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init topic", &tree, &[])
            .unwrap();
    }
    repo
}

#[test]
fn cmd_inbox_ack_commits_inbox_clear_and_archive() {
    let dir = tempdir().unwrap();
    let repo = make_topic_in_repo(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    inbox::append_new(&topic, "first entry", None).unwrap();

    // Capture HEAD before the ack so we can assert it advances by
    // exactly one commit.
    let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();

    let entries = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
    assert_eq!(entries.len(), 1);
    let h = entries[0].digest.clone();

    run_inbox_ack(TOPIC, &[h], dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("inbox-ack must succeed");

    // HEAD advanced by exactly one commit.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    assert_ne!(head_commit.id(), head_before, "HEAD must advance");
    let parent = head_commit.parent(0).unwrap();
    assert_eq!(parent.id(), head_before, "exactly one new commit");

    // Commit message header.
    let message = head_commit.message().unwrap_or("");
    let expected_prefix = format!("chore({TOPIC}): consume 1 inbox item(s) for cycle-");
    assert!(
        message.starts_with(&expected_prefix),
        "expected header `{expected_prefix}`, got: {message:?}"
    );

    // Tree contains both files. INBOX.md is empty (cleared); archive
    // contains the original entry text.
    let tree = head_commit.tree().unwrap();
    let inbox_entry = tree
        .get_path(Path::new(&format!("__threads__/{TOPIC}/INBOX.md")))
        .expect("INBOX in tree");
    let inbox_blob = inbox_entry.to_object(&repo).unwrap().peel_to_blob().unwrap();
    assert!(
        inbox_blob.content().is_empty(),
        "cleared INBOX must be empty in commit tree, got {} bytes",
        inbox_blob.content().len()
    );

    // Find the archive's cycle-NNN/INBOX-consumed.md (cycle is 1 in
    // this fixture because make_topic seeded cycle-001).
    let archive_path = format!("__threads__/{TOPIC}/cycles/cycle-001/INBOX-consumed.md");
    let archive_entry = tree
        .get_path(Path::new(&archive_path))
        .expect("INBOX-consumed in tree");
    let archive_blob = archive_entry.to_object(&repo).unwrap().peel_to_blob().unwrap();
    let archive_text = std::str::from_utf8(archive_blob.content()).unwrap();
    assert!(
        archive_text.contains("first entry"),
        "archive blob must contain entry text, got: {archive_text:?}"
    );

    // Repo must be fully clean (tracked-only: this fixture plants no
    // `.gitignore`) after the audit-trail commit — the on-disk index
    // must be refreshed for both committed paths, not just HEAD.
    common::assert_repo_clean_tracked(&repo, "cmd_inbox_ack_commits_inbox_clear_and_archive");
}

/// Commit `HANDOFF.md` + `ARTIFACTS.md` for cycle-001 together with the
/// current INBOX.md under commit subject `subject`, leaving the cycle
/// dir sealed in HEAD (and the tree tracked-clean).
fn commit_cycle_one_files(repo: &Repository, root: &Path, subject: &str) {
    let cycle_rel = Path::new("__threads__").join(TOPIC).join("cycles").join("cycle-001");
    fs::write(root.join(&cycle_rel).join("HANDOFF.md"), "---\ncycle: 1\n---\n").unwrap();
    fs::write(root.join(&cycle_rel).join("ARTIFACTS.md"), "# Artifacts\n").unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(&cycle_rel.join("HANDOFF.md")).unwrap();
    idx.add_path(&cycle_rel.join("ARTIFACTS.md")).unwrap();
    idx.add_path(&Path::new("__threads__").join(TOPIC).join("INBOX.md")).unwrap();
    idx.write().unwrap();
    let tree = repo.find_tree(idx.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, subject, &tree, &[&parent]).unwrap();
}

/// Assert an ack against a sealed latest cycle is refused with facts
/// only and writes nothing: no archive, INBOX.md and cycle dir
/// byte-identical, HEAD unmoved, tracked tree clean.
fn assert_ack_refused_for_sealed_cycle(close_subject: &str, expect_in_message: &str) {
    let dir = tempdir().unwrap();
    let repo = make_topic_in_repo(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    // A PI note arrives after the cycle was sealed (no open cycle).
    inbox::append_new(&topic, "late PI note", None).unwrap();
    commit_cycle_one_files(&repo, dir.path(), close_subject);
    let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();
    let inbox_before = read_inbox(dir.path(), TOPIC);
    let cycle_dir = dir.path().join("__threads__").join(TOPIC).join("cycles").join("cycle-001");
    let listing = |d: &Path| {
        let mut names: Vec<String> = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let dir_before = listing(&cycle_dir);
    let h = inbox::parse(&inbox_before).entries[0].digest.clone();

    let err = run_inbox_ack(TOPIC, &[h], dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("ack with no open cycle must be refused");
    let refused = common::expect_refused(&err).to_string();
    assert!(
        refused.contains("cycle-001") && refused.contains(expect_in_message),
        "refusal must state the cycle facts, got: {refused}"
    );

    assert!(
        !cycle_dir.join("INBOX-consumed.md").exists(),
        "nothing may be archived into a sealed cycle dir"
    );
    assert_eq!(dir_before, listing(&cycle_dir), "cycle dir must be unchanged");
    assert_eq!(inbox_before, read_inbox(dir.path(), TOPIC), "INBOX.md must be unchanged");
    assert_eq!(
        head_before,
        repo.head().unwrap().peel_to_commit().unwrap().id(),
        "no audit-trail commit on refusal"
    );
    common::assert_repo_clean_tracked(&repo, "inbox-ack refusal");
}

/// NEW: after a finished cycle (close commit present, tag absent as in a
/// tagless clone) `inbox-ack` must not write `INBOX-consumed.md` into
/// the finalized cycle dir or commit it.
#[test]
fn cmd_inbox_ack_refuses_to_archive_into_finalized_cycle() {
    assert_ack_refused_for_sealed_cycle("chore(alpha): close cycle-001", "finalized");
}

/// NEW: files committed in HEAD but no close commit or tag is treated as
/// sealed too (not known to be open).
#[test]
fn cmd_inbox_ack_refuses_to_archive_into_committed_unsealed_cycle() {
    assert_ack_refused_for_sealed_cycle("wip: hand-committed handoff", "HANDOFF.md");
}

/// NEW: an ack before any `begin-cycle` (no cycle directory on disk) is
/// refused and creates nothing: a `cycle-001/` made by the ack would be
/// an open orphan blocking the next `begin-cycle`. Covers both the git
/// and the plain-directory call paths.
#[test]
fn cmd_inbox_ack_refuses_when_topic_has_no_cycle_dir() {
    for with_git in [true, false] {
        let dir = tempdir().unwrap();
        let fm = common::default_status(TOPIC, TopicState::Active);
        let repo = with_git.then(|| make_topic_in_repo(dir.path(), TOPIC, &fm));
        if repo.is_none() {
            make_topic(dir.path(), TOPIC, &fm);
        }
        let topic_dir = dir.path().join("__threads__").join(TOPIC);
        fs::remove_dir_all(topic_dir.join("cycles")).unwrap();
        let topics = enumerate_topics(dir.path()).unwrap();
        let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

        inbox::append_new(&topic, "early PI note", None).unwrap();
        let inbox_before = read_inbox(dir.path(), TOPIC);
        let h = inbox::parse(&inbox_before).entries[0].digest.clone();

        let err = run_inbox_ack(TOPIC, &[h], dir.path(), OutputMode::Human, &ColorConfig::disabled())
            .expect_err("ack with no cycle directory must be refused");
        let refused = common::expect_refused(&err).to_string();
        assert!(
            refused.contains(TOPIC)
                && refused.contains("no cycle directory")
                && refused.contains("INBOX.md was not modified"),
            "git={with_git}: refusal must state the facts, got: {refused}"
        );
        assert!(
            !topic_dir.join("cycles").exists(),
            "git={with_git}: the refused ack must not create a cycle dir"
        );
        assert_eq!(
            inbox_before,
            read_inbox(dir.path(), TOPIC),
            "git={with_git}: INBOX.md must be unchanged"
        );
    }
}

#[test]
fn cmd_inbox_ack_no_commit_when_no_items() {
    let dir = tempdir().unwrap();
    let repo = make_topic_in_repo(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    inbox::append_new(&topic, "untouched", None).unwrap();

    let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();
    run_inbox_ack(TOPIC, &[], dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("empty ack succeeds");
    let head_after = repo.head().unwrap().peel_to_commit().unwrap().id();

    assert_eq!(
        head_before, head_after,
        "HEAD must NOT advance when acked == 0"
    );
}

/// v0.9.2 shared_read_errors leaf. R01 (the untyped-error inventory)
/// missed this site entirely: `commit_inbox_ack`'s "repository has no
/// workdir" guard was a bare `anyhow!(...)`, falling through to
/// E_INTERNAL/15 instead of the correct E_REFUSED/7. Reachable when
/// `project_root` opens as a real (bare) git repository — so the
/// `acked > 0` branch takes the `Repository::open` `Ok` arm — but has
/// no working directory to build a scoped commit against.
#[test]
fn cmd_inbox_ack_bare_repo_workdir_missing_is_refused() {
    let dir = tempdir().unwrap();
    Repository::init_bare(dir.path()).expect("init bare repo");
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();
    inbox::append_new(&topic, "entry body", None).unwrap();

    let entries = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
    let h = entries[0].digest.clone();

    let err = run_inbox_ack(TOPIC, &[h], dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("bare repo with no workdir must be refused");
    common::expect_refused(&err);
}

// --- argv parsing: --items accepts space-separated multi-value ---------------

/// Regression test for the LLM-ergonomic flag shape:
/// `umbod inbox-ack <topic> --items id1 id2 [id3 ...]` must parse with
/// every id consumed into `items`, alongside the legacy
/// comma-separated single-value form. Both must produce the same
/// `Vec<String>`.
#[test]
fn inbox_ack_accepts_space_separated_items() {
    let id1 = "a".repeat(64);
    let id2 = "b".repeat(64);

    // Space-separated form — the LLM-friendly shape.
    let cli =
        Cli::try_parse_from(["umbod", "inbox-ack", "alpha", "--items", &id1, &id2]).expect("parses");
    let Command::InboxAck { topic, items, .. } = cli.command else {
        panic!("expected InboxAck variant, got {:?}", cli.command);
    };
    assert_eq!(topic, "alpha");
    assert_eq!(
        items,
        vec![id1.clone(), id2.clone()],
        "space-separated --items must yield 2 ids"
    );

    // Comma-separated form — back-compat.
    let combined = format!("{id1},{id2}");
    let cli =
        Cli::try_parse_from(["umbod", "inbox-ack", "alpha", "--items", &combined]).expect("parses");
    let Command::InboxAck { items, .. } = cli.command else {
        panic!("expected InboxAck variant");
    };
    assert_eq!(
        items,
        vec![id1, id2],
        "comma-separated --items must yield the same 2 ids"
    );
}
