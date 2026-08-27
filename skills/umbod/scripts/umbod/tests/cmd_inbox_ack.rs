//! Integration tests for `umbod inbox-ack <topic> --items i1,i2,...`.
//!
//! Tests cover:
//! - happy path: 3 entries written, ack 2 → INBOX has 1 left,
//!   `cycle-NNN/INBOX-consumed.md` archives the 2 acked entries;
//! - mismatch refusal: ack with a bogus hash → error, INBOX untouched;
//! - concurrent append during ack: a thread that calls
//!   `append_inbox` while ack runs blocks on the flock and its entry
//!   survives in the post-ack INBOX;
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
use umbod::commands::llm::inbox_ack::{entry_digest, run_inbox_ack, split_entries};
use umbod::state::{StatusFrontmatter, TopicState};
use umbod::topics::{append_inbox, enumerate_topics};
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

#[test]
fn cmd_inbox_ack_happy_path_archives_and_clears_acked_entries() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    // Real INBOX entries are blank-line separated multi-line blocks
    // (the PI `umbod inbox` writer emits timestamp + body + blank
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
        OutputMode::Human,
        &ColorConfig::disabled(),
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-1\nreal entry one\n\n").unwrap();
    append_inbox(&topic, "ts-2\nreal entry two\n\n").unwrap();
    let before = read_inbox(dir.path(), TOPIC);

    let bogus = "0".repeat(64);
    let err = run_inbox_ack(TOPIC, std::slice::from_ref(&bogus), dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("mismatched id must error");
    // v0.9.2 shared_read_errors leaf: unmatched INBOX item ids used to
    // be a bare `anyhow!(...)`, falling through to E_INTERNAL/15
    // instead of the documented E_NOTFOUND/4.
    common::expect_not_found(&err);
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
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
        run_inbox_ack(TOPIC, &[h_a, h_b], dir_a.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ack ok");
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
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-1\nbatch-1 entry\n\n").unwrap();
    append_inbox(&topic, "ts-2\nbatch-2 entry\n\n").unwrap();

    // First pass: ack batch-1.
    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    let h1 = entry_digest(&entries[0]);
    run_inbox_ack(TOPIC, &[h1], dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    // Second pass: ack batch-2. Archive must now contain BOTH entries.
    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    assert_eq!(entries.len(), 1, "only batch-2 left after first ack");
    let h2 = entry_digest(&entries[0]);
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
    let final_entries = split_entries(&final_inbox);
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

    append_inbox(&topic, "ts-x\nuntouched\n\n").unwrap();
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

    append_inbox(&topic, "ts-1\nfirst entry\n\n").unwrap();

    // Capture HEAD before the ack so we can assert it advances by
    // exactly one commit.
    let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();

    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    assert_eq!(entries.len(), 1);
    let h = entry_digest(&entries[0]);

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

#[test]
fn cmd_inbox_ack_no_commit_when_no_items() {
    let dir = tempdir().unwrap();
    let repo = make_topic_in_repo(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.into_iter().find(|t| t.slug == TOPIC).unwrap();

    append_inbox(&topic, "ts-x\nuntouched\n\n").unwrap();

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
    append_inbox(&topic, "ts-1\nentry body\n\n").unwrap();

    let entries = split_entries(&read_inbox(dir.path(), TOPIC));
    let h = entry_digest(&entries[0]);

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
