//! Integration tests for `umbod inbox` (the `answer` grammar over `src/inbox.rs`).
//!
//! Guards:
//! - G3: a new entry's format, `max+1` key, order, one block per TEXT;
//! - G4: `--re-cycle` reaches the `InboxReCycle` classifier signal, for
//!   new entries and for `--replace`;
//! - G5: `--add` / `--replace` / `--remove` change only the target;
//! - G6: the CLI argument shapes and exit codes on the spawned binary;
//! - concurrent appends from two threads do not interleave (the lock in
//!   [`umbod::inbox::append_new`] holds), and a missing `__threads__/`
//!   is `E_NOTFOUND`.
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
use umbod::commands::pi::inbox::{run_inbox, InboxMutation};
use umbod::state::{
    classify_signal, SignalClass, SnapshotLoader, StatusFrontmatter,
    TopicState,
};
use umbod::inbox;
use umbod::topics::enumerate_topics;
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

/// Run `umbod inbox` through the library handler (human mode, no colour).
fn inbox_run(root: &Path, topic: &str, mutation: InboxMutation) -> anyhow::Result<()> {
    run_inbox(topic, mutation, root, OutputMode::Human, &ColorConfig::disabled())
}

fn new_entry(text: &str, re_cycle: Option<u32>) -> InboxMutation {
    InboxMutation::New { text: text.to_owned(), re_cycle }
}

/// G3: a new entry is `KEY\nTIMESTAMP\nBODY` closed by a blank line, keys
/// mint `max+1`, entries keep their order, and a TEXT with a blank line
/// inside stays one block (else it would parse as a second, unkeyed one).
#[test]
fn cmd_inbox_new_entries_format_keys_order_and_single_block() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    inbox_run(dir.path(), TOPIC, new_entry("first note", None)).unwrap();
    inbox_run(dir.path(), TOPIC, new_entry("second\n\nnote with a blank line", Some(2))).unwrap();
    inbox_run(dir.path(), TOPIC, new_entry("third note", None)).unwrap();

    let body = read_inbox(dir.path(), TOPIC);
    let parsed = inbox::parse(&body);
    assert_eq!(parsed.entries.len(), 3, "one block per TEXT, got: {body}");

    let keys: Vec<_> = parsed.entries.iter().map(|e| e.key.as_deref()).collect();
    assert_eq!(keys, [Some("N-001"), Some("N-002"), Some("N-003")], "max+1 keys, got: {body}");
    for e in &parsed.entries {
        assert!(e.timestamp.is_some(), "timestamp stays its own line: {:?}", e.block);
        assert!(e.block.starts_with(&format!("{}\n", e.key.as_deref().unwrap())), "key line first: {:?}", e.block);
    }
    assert_eq!(parsed.entries[0].body, "first note");
    assert_eq!(parsed.entries[1].body, "re: cycle-002 second\nnote with a blank line");
    assert_eq!(parsed.entries[2].body, "third note");
    assert!(body.contains("\nre: cycle-002 second\n"), "re-cycle marker is line-anchored: {body}");
    assert!(body.ends_with("third note\n\n"), "entry closed by a blank line: {body:?}");
}

/// Spawn the real binary and return `(exit_code, stdout, stderr)`.
fn spawn_inbox(root: &Path, args: &[&str]) -> (i32, String, String) {
    let out = std::process::Command::new(common::umbod_bin())
        .args(args)
        .current_dir(root)
        .output()
        .expect("spawn umbod");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

/// Spawn the binary and require success.
fn spawn_ok(root: &Path, args: &[&str]) {
    let (code, stdout, stderr) = spawn_inbox(root, args);
    assert_eq!(code, 0, "{args:?}: stdout={stdout} stderr={stderr}");
}

/// G4: `--re-cycle` is not silently dropped on the real CLI: the
/// classifier sees an `InboxReCycle` signal after a new entry and after
/// a `--replace`.
#[test]
fn cmd_inbox_re_cycle_detected_as_inbox_re_cycle_signal() {
    for replace in [false, true] {
        let dir = tempdir().unwrap();
        make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::NeedsPiReview));
        if replace {
            spawn_ok(dir.path(), &["inbox", "-t", TOPIC, "plain"]);
            spawn_ok(dir.path(), &["inbox", "-t", TOPIC, "-i", "N-1", "--replace", "--re-cycle", "1", "PI feedback"]);
        } else {
            spawn_ok(dir.path(), &["inbox", "-t", TOPIC, "--re-cycle", "1", "PI feedback"]);
        }

        let topic_root = dir.path().join("__threads__").join(TOPIC);
        let signal = classify_signal(&topic_root, TOPIC, &EmptySnapshots).expect("classify");
        assert_eq!(signal, SignalClass::InboxReCycle { cycle: 1 }, "replace={replace}");
    }
}

/// G5: `--add` / `--replace` / `--remove` on the real CLI change only the
/// target entry (`-i N-2` canonicalizes to `N-002`); key and timestamp
/// stay, and the neighbours and a legacy unkeyed block are byte-identical.
#[test]
fn cmd_inbox_edits_change_only_the_target_entry() {
    for (label, flag, text) in [("add", "--add", Some("appended")), ("replace", "--replace", Some("replaced")), ("remove", "--remove", None)] {
        let dir = tempdir().unwrap();
        make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
        let path = dir.path().join("__threads__").join(TOPIC).join("INBOX.md");
        fs::write(&path, "# Inbox\n\nlegacy unkeyed note\n\n").unwrap();
        for t in ["keep me intact", "edit me next", "also intact"] {
            spawn_ok(dir.path(), &["inbox", "-t", TOPIC, t]);
        }
        let before = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;

        let mut args = vec!["inbox", "-t", TOPIC, "-i", "N-2", flag];
        args.extend(text);
        spawn_ok(dir.path(), &args);

        let after = inbox::parse(&read_inbox(dir.path(), TOPIC)).entries;
        let neighbours = |v: &[inbox::Entry]| -> Vec<String> {
            v.iter().filter(|e| e.key.as_deref() != Some("N-002")).map(|e| e.block.clone()).collect()
        };
        assert_eq!(neighbours(&after), neighbours(&before), "{label}: neighbours byte-identical");
        assert!(after.iter().any(|e| e.key.is_none()), "{label}: legacy block still present");

        let old = before.iter().find(|e| e.key.as_deref() == Some("N-002")).unwrap();
        let target = after.iter().find(|e| e.key.as_deref() == Some("N-002"));
        match (label, target) {
            ("remove", t) => assert!(t.is_none(), "remove: target gone"),
            (_, Some(t)) => {
                assert_eq!(t.timestamp, old.timestamp, "{label}: timestamp kept");
                let want = if label == "add" { "edit me next\nappended" } else { "replaced" };
                assert_eq!(t.body, want, "{label}: target body");
            }
            (_, None) => panic!("{label}: target entry vanished"),
        }
    }
}

/// G6: every argument shape on the real binary, with its exit code and a
/// fragment of the diagnostic. Refusals must leave INBOX.md untouched.
#[test]
fn cmd_inbox_cli_argument_shapes_and_exit_codes() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    // A second topic makes `-t al` ambiguous while `-t alph` stays unique.
    let sibling = dir.path().join("__threads__").join("alpine");
    fs::create_dir_all(&sibling).unwrap();
    fs::copy(dir.path().join("__threads__").join(TOPIC).join("STATUS.md"), sibling.join("STATUS.md")).unwrap();
    fs::write(sibling.join("INBOX.md"), "# Inbox\n").unwrap();
    inbox_run(dir.path(), TOPIC, new_entry("seed", None)).unwrap();
    let seeded = read_inbox(dir.path(), TOPIC);

    // (args, exit code, stderr fragments, does it write?)
    let rows: &[(&[&str], i32, &[&str], bool)] = &[
        (&["inbox", "-t", TOPIC, "--add", "x"], 2, &["--id"], false),
        (&["inbox", "-t", TOPIC, "--replace", "x"], 2, &["--id"], false),
        (&["inbox", "-t", TOPIC, "--remove"], 2, &["--id"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "x"], 2, &["--add|--replace|--remove"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "--remove", "x"], 8, &["forbidden with --remove"], false),
        (&["inbox", "-t", TOPIC], 8, &["TEXT is required"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "--replace"], 8, &["TEXT is required"], false),
        (&["inbox", "-t", TOPIC, "   "], 8, &["must not be empty"], false),
        (&["inbox", "x"], 8, &["requires -t"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "--add", "--re-cycle", "1", "x"], 2, &["--re-cycle"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "--remove", "--re-cycle", "1"], 2, &["--re-cycle"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-001", "--add", "--append", "x"], 2, &["--append"], false),
        (&["inbox", "-t", TOPIC, "stray", "--append", "x"], 8, &["drop the positional"], false),
        (&["inbox", "-t", TOPIC, "-i", "N-999", "--replace", "x"], 4, &["`N-999` not found in", "/alpha/INBOX.md"], false),
        (&["inbox", "-t", "ghost", "x"], 4, &["ghost"], false),
        (&["inbox", "-t", "al", "x"], 7, &["alpine"], false),
        // Writing rows last: `-t alph` resolves to `alpha`; the legacy
        // positional-topic `--append` shape works and prints a note.
        (&["inbox", "-t", "alph", "via pattern"], 0, &[], true),
        (&["inbox", TOPIC, "-a", "via legacy"], 0, &["umbod inbox -t"], true),
    ];
    for (args, code, needles, writes) in rows {
        let (got, stdout, stderr) = spawn_inbox(dir.path(), args);
        assert_eq!(got, *code, "{args:?}: exit code; stdout={stdout} stderr={stderr}");
        for needle in *needles {
            assert!(stderr.contains(needle), "{args:?}: stderr must contain {needle:?}, got: {stderr}");
        }
        if !writes {
            assert_eq!(read_inbox(dir.path(), TOPIC), seeded, "{args:?}: refusal must not write");
        }
    }
    let body = read_inbox(dir.path(), TOPIC);
    assert!(body.contains("via pattern") && body.contains("via legacy"), "writing rows landed: {body}");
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

    let err = inbox_run(dir.path(), TOPIC, new_entry("text", None))
        .expect_err("missing __threads__ must error");
    common::expect_not_found(&err);
}

#[test]
fn cmd_inbox_append_two_appends_serialise_under_flock() {
    // Two concurrent threads each append 50 entries via
    // `inbox::append_new`. After both join, the resulting INBOX must
    // contain every line from both threads (no dropped entries), no two
    // markers may share a line (no interleaved bytes), and the 100 minted
    // keys must be distinct (mint and write share one lock).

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
            (0..n)
                .map(|i| {
                    let text = format!("[{label}] entry-{i:03}");
                    inbox::append_new(&topic, &text, None).expect("append")
                })
                .collect::<Vec<String>>()
        }));
    }
    let mut keys: Vec<String> = Vec::new();
    for h in handles {
        keys.extend(h.join().expect("thread join"));
    }
    let total = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), total, "every append must mint a distinct key");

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
