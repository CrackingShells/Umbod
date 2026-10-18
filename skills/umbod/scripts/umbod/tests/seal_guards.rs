//! Tag-independent seal classification and the destructive-path guards
//! that depend on it (v0.11.0 `cycle_seal_guards` leaf).
//!
//! Evidence: round-07 scenario A. In a `git clone --no-tags` the
//! `cycle/<slug>/<NNN>` tags are absent, so the old tag-only predicate
//! called a finished cycle an "orphan" and `begin-cycle --abort-prior`
//! (or `abort-cycle`) deleted it. Every test here models that clone by
//! building a real finished cycle through the library handlers and then
//! deleting the tag.
//!
//! The suite drives the library handlers in-process and reuses
//! `tests/common`; the scaffold helpers are copied locally per the
//! file-local convention (see `cmd_finish_cycle.rs`).

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use git2::{Oid, Repository};
use tempfile::{tempdir, TempDir};
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::abort_cycle::run_abort_cycle;
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::status::run_status_to;
use umbod::cycles::{
    create_cycle_dir, cycle_dir_path, cycle_seal, detect_orphan_cycle, detect_untagged_finalized_cycle,
    write_cycle_files, CycleSeal, FinishCycleArgs as WriteArgs, Outcome,
};
use umbod::topics::{enumerate_topics, Topic};
use umbod::ux::color::ColorConfig;

const SLUG: &str = "alpha";

// --- fixtures ---------------------------------------------------------------

/// Scaffold `__threads__/<slug>/` on main and commit it.
///
/// NOT moved to `tests/common`: this copy matches `cmd_finish_cycle.rs`'s
/// 4-arg shape with the cadence/threshold pinned, and the `scaffold_*`
/// family has 3+ incompatible signatures across the suite.
fn scaffold_topic_in_main(main_root: &Path, slug: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: per-cycle\n\
         stall_threshold: 3\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    common::write_gitignore(main_root, &["wl.md", "draft.md"]);
    common::commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Create `topic/<slug>` from HEAD and switch HEAD onto it.
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    repo.set_head(&format!("refs/heads/{branch_name}")).unwrap();
}

fn topic_of(dir: &Path) -> Topic {
    enumerate_topics(dir)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == SLUG)
        .expect("topic enumerable")
}

/// Author the active cycle's WORKLOG.md in place, uncommitted.
fn author_worklog(dir: &Path, cycle_n: u32) {
    let path = cycle_dir_path(&topic_of(dir), cycle_n).join("WORKLOG.md");
    let mut content = fs::read_to_string(&path).unwrap_or_default();
    content.push_str("\nAuthored by the seal-guard fixture.\n");
    fs::write(&path, content).unwrap();
}

fn begin(dir: &Path, resume: bool, abort_prior: bool) -> anyhow::Result<()> {
    run_begin_cycle(dir, SLUG, resume, abort_prior, OutputMode::Human, &ColorConfig::disabled())
}

fn finish(dir: &Path) -> anyhow::Result<()> {
    let args = FinishCycleArgs {
        topic: SLUG.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    run_finish_cycle(&args, dir).map(|_| ())
}

fn ack(dir: &Path) {
    run_ack(SLUG, dir, OutputMode::Human, &ColorConfig::disabled()).expect("ack");
}

fn status_text(dir: &Path) -> String {
    let mut buf: Vec<u8> = Vec::new();
    run_status_to(dir, false, OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect("status must succeed");
    String::from_utf8(buf).expect("utf-8")
}

/// One real finished cycle (cycle-000), HEAD back on main, the
/// `cycle/alpha/000` tag then deleted: the tagless-clone shape.
fn tagless_clone_project() -> (TempDir, Oid) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    finish(dir.path()).expect("finish-cycle 0");
    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "finish-cycle must leave HEAD on the PI branch"
    );
    let tag = umbod::git_ops::cycle_tag_name(SLUG, 0);
    repo.tag_delete(&tag).expect("delete cycle tag");
    let close = find_close_commit(&repo, 0);
    (dir, close)
}

/// Independent (test-side) lookup of the close commit by subject, over
/// every parent of every commit reachable from HEAD.
fn find_close_commit(repo: &Repository, n: u32) -> Oid {
    let want = format!("chore({SLUG}): close cycle-{n:03}");
    let mut walk = repo.revwalk().unwrap();
    walk.push_head().unwrap();
    for oid in walk {
        let oid = oid.unwrap();
        let commit = repo.find_commit(oid).unwrap();
        if commit.summary() == Some(want.as_str()) {
            return oid;
        }
    }
    panic!("close commit `{want}` not reachable from HEAD");
}

fn short(oid: Oid) -> String {
    oid.to_string()[..7].to_owned()
}

/// Bytes of the three per-cycle files, for before/after comparisons.
fn cycle_bytes(dir: &Path, n: u32) -> Vec<(String, Vec<u8>)> {
    let cycle_dir = cycle_dir_path(&topic_of(dir), n);
    umbod::cycles::CYCLE_FILES
        .iter()
        .map(|name| {
            let bytes = fs::read(cycle_dir.join(name))
                .unwrap_or_else(|e| panic!("cycle-{n:03}/{name} unreadable: {e}"));
            ((*name).to_owned(), bytes)
        })
        .collect()
}

/// Assert `msg` states facts only: no remedy, no flag, no command.
fn assert_fact_only(msg: &str) {
    for banned in [
        "--resume",
        "--abort-prior",
        "--abort",
        "umbod ",
        "begin-cycle",
        "recover",
        "unsealed",
        "pass ",
    ] {
        assert!(!msg.contains(banned), "message must not contain `{banned}`; got: {msg}");
    }
    assert!(!msg.contains("  "), "message must not carry stray runs of spaces; got: {msg}");
}

// --- 1. status states facts only ---------------------------------------------

#[test]
fn seal_tagless_clone_status_states_facts_only() {
    let (dir, close) = tagless_clone_project();
    let out = status_text(dir.path());

    for banned in ["unsealed", "--resume", "--abort-prior"] {
        assert!(!out.contains(banned), "status must not contain `{banned}`; got: {out}");
    }
    assert!(
        out.contains(&short(close)),
        "status must name the close commit {}; got: {out}",
        short(close)
    );
    assert!(
        out.contains("cycle/alpha/000"),
        "status must name the missing tag; got: {out}"
    );
    let want = format!(
        "alpha cycle-000 is finalized at {} but tag cycle/alpha/000 is absent; \
         tags are not pushed by default",
        short(close)
    );
    assert!(out.contains(&want), "expected `{want}`; got: {out}");

    // STRENGTHENED: the classification itself, not only the rendering.
    let repo = Repository::open(dir.path()).unwrap();
    let topic = topic_of(dir.path());
    assert_eq!(
        cycle_seal(&topic, &repo, 0).unwrap(),
        CycleSeal::Finalized { tagged: false, close_commit: Some(close) }
    );
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), None);
    assert_eq!(
        detect_untagged_finalized_cycle(&topic, &repo).unwrap(),
        Some((0, Some(close)))
    );
}

// --- 2. begin-cycle opens the next cycle -------------------------------------

#[test]
fn seal_tagless_clone_begin_opens_next_cycle() {
    let (dir, _close) = tagless_clone_project();
    let before = cycle_bytes(dir.path(), 0);

    ack(dir.path());
    begin(dir.path(), false, false).expect("begin-cycle must open cycle-001, not refuse");

    let topic = topic_of(dir.path());
    assert!(cycle_dir_path(&topic, 1).is_dir(), "cycle-001 must exist");
    assert_eq!(cycle_bytes(dir.path(), 0), before, "cycle-000 bytes must be unchanged");
}

// --- 3. abort-cycle and --abort-prior leave a finalized cycle alone ----------

#[test]
fn seal_abort_refuses_finalized_untagged() {
    let (dir, close) = tagless_clone_project();
    let before = cycle_bytes(dir.path(), 0);

    let err = run_abort_cycle(dir.path(), SLUG).unwrap_err();
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("cycle-000"), "refusal must name the cycle; got: {msg}");
    assert!(msg.contains(&short(close)), "refusal must name the close commit; got: {msg}");
    assert!(msg.contains("cycle/alpha/000"), "refusal must name the tag; got: {msg}");
    assert_fact_only(&msg);

    assert!(cycle_dir_path(&topic_of(dir.path()), 0).is_dir());
    assert_eq!(cycle_bytes(dir.path(), 0), before, "cycle-000 must be byte-identical");
}

#[test]
fn seal_abort_prior_leaves_finalized_untouched() {
    let (dir, _close) = tagless_clone_project();
    let before = cycle_bytes(dir.path(), 0);

    ack(dir.path());
    // `--abort-prior` has no Open cycle to discard, so it behaves like a
    // plain begin-cycle: cycle-001 opens and cycle-000 survives untouched.
    begin(dir.path(), false, true).expect("--abort-prior must not fail when nothing is open");

    assert!(cycle_dir_path(&topic_of(dir.path()), 1).is_dir(), "cycle-001 must exist");
    assert_eq!(cycle_bytes(dir.path(), 0), before, "cycle-000 must be byte-identical");
}

// --- 4. committed by hand, no close commit -----------------------------------

#[test]
fn seal_committed_unsealed_is_refused() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);

    // Seal the triple, then commit it by hand: HANDOFF/ARTIFACTS are in
    // HEAD's tree, but no `close cycle-000` commit and no tag exist.
    let topic = topic_of(dir.path());
    let empty: Vec<String> = Vec::new();
    write_cycle_files(
        &topic,
        0,
        WriteArgs {
            next_decision: "decide",
            artifacts: &empty,
            roadmap_refs: &empty,
            outcome: Outcome::Open,
        },
    )
    .unwrap();
    common::commit_workdir(dir.path(), "manual: commit the sealed triple by hand");
    assert!(
        repo.find_reference(&umbod::cycles::cycle_hash_ref_name(SLUG, 0)).is_err(),
        "fixture must not carry a cycle-hash ref"
    );
    let before = cycle_bytes(dir.path(), 0);
    assert_eq!(
        cycle_seal(&topic_of(dir.path()), &repo, 0).unwrap(),
        CycleSeal::CommittedUnsealed
    );

    let err = run_abort_cycle(dir.path(), SLUG).unwrap_err();
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("cycle-000"), "refusal must name the cycle; got: {msg}");
    assert!(msg.contains("no close commit"), "refusal must state the absence; got: {msg}");
    assert!(msg.contains("cycle/alpha/000"), "refusal must name the tag; got: {msg}");
    assert_fact_only(&msg);
    assert_eq!(cycle_bytes(dir.path(), 0), before, "cycle-000 must be byte-identical");

    // The status advisory for this shape is a fact too, with no remedy.
    let out = status_text(dir.path());
    assert!(
        out.contains("alpha cycle-000 has HANDOFF.md and ARTIFACTS.md committed but no close commit"),
        "status must state the committed-unsealed fact; got: {out}"
    );
    assert!(!out.contains("--resume") && !out.contains("--abort-prior"), "got: {out}");
}

// --- 5-7. classification edge cases ------------------------------------------

#[test]
fn seal_open_cycle_still_orphan() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    // WORKLOG authored, never committed, never sealed: a genuinely open cycle.
    author_worklog(dir.path(), 0);

    let topic = topic_of(dir.path());
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), Some(0));
    // STRENGTHENED: the classification, and the sibling predicate stays silent.
    assert_eq!(cycle_seal(&topic, &repo, 0).unwrap(), CycleSeal::Open);
    assert_eq!(detect_untagged_finalized_cycle(&topic, &repo).unwrap(), None);
}

#[test]
fn seal_unborn_head_is_open() {
    // `cmd_dashboard.rs::finalize_cycle_without_tag` shape: no commit at
    // all, sealed files only on disk.
    let dir = tempdir().unwrap();
    let repo = Repository::init(dir.path()).expect("init");
    let slug_dir = dir.path().join("__threads__").join(SLUG);
    fs::create_dir_all(&slug_dir).unwrap();
    fs::write(
        slug_dir.join("STATUS.md"),
        format!(
            "---\ntopic: {SLUG}\nstate: active\npriority: normal\nreview_cadence: per-cycle\n\
             stall_threshold: 3\nescalation_reason: null\nproposed_resolution: false\n---\nbody\n"
        ),
    )
    .unwrap();
    fs::write(slug_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(slug_dir.join("INBOX.md"), "").unwrap();
    fs::write(slug_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    let topic = topic_of(dir.path());
    create_cycle_dir(&topic, 0).unwrap();
    fs::write(cycle_dir_path(&topic, 0).join("WORKLOG.md"), "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    write_cycle_files(
        &topic,
        0,
        WriteArgs {
            next_decision: "decide",
            artifacts: &empty,
            roadmap_refs: &empty,
            outcome: Outcome::Open,
        },
    )
    .unwrap();

    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), Some(0));
    // STRENGTHENED: unborn HEAD means nothing is committed, so Open (no panic).
    assert_eq!(cycle_seal(&topic, &repo, 0).unwrap(), CycleSeal::Open);
    let out = status_text(dir.path());
    assert!(out.contains("cycle-000"), "status must report the open cycle; got: {out}");
}

#[test]
fn seal_symlinked_project_path() {
    let (dir, close) = tagless_clone_project();
    let link_parent = tempdir().unwrap();
    let link: PathBuf = link_parent.path().join("via-link");
    std::os::unix::fs::symlink(dir.path(), &link).unwrap();

    // Through the symlink a finalized-untagged cycle is still not an
    // orphan: classification must not depend on the spelling of the path.
    let repo = Repository::open(&link).unwrap();
    let topic = topic_of(&link);
    assert_eq!(detect_orphan_cycle(&topic, &repo).unwrap(), None);
    assert_eq!(
        cycle_seal(&topic, &repo, 0).unwrap(),
        CycleSeal::Finalized { tagged: false, close_commit: Some(close) },
        "the seal must not depend on how the project path is spelled"
    );
}

/// NEW: the abort-cycle refusal also holds when the project is reached
/// through a symlinked path.
#[test]
fn seal_abort_refuses_through_symlinked_path() {
    let (dir, _close) = tagless_clone_project();
    let link_parent = tempdir().unwrap();
    let link: PathBuf = link_parent.path().join("via-link");
    std::os::unix::fs::symlink(dir.path(), &link).unwrap();

    let before = cycle_bytes(dir.path(), 0);
    let err = run_abort_cycle(&link, SLUG).unwrap_err();
    common::expect_refused(&err);
    assert_eq!(cycle_bytes(dir.path(), 0), before);
}

// --- 8. finish-cycle's pre-tag reclaim never unlinks tracked files -----------

#[test]
fn seal_reclaim_never_unlinks_tracked_files() {
    let (dir, _close) = tagless_clone_project();
    let before = cycle_bytes(dir.path(), 0);

    // Completion of the interrupted transaction is a later leaf; here the
    // re-run may fail, but it must not unlink HANDOFF/ARTIFACTS, which are
    // committed in HEAD.
    let _ = finish(dir.path());

    let cycle_dir = cycle_dir_path(&topic_of(dir.path()), 0);
    for name in umbod::cycles::FINISH_SYNTHESIZED_FILES {
        assert!(cycle_dir.join(name).exists(), "{name} must still exist");
    }
    assert_eq!(cycle_bytes(dir.path(), 0), before, "cycle-000 must be byte-identical");
}

// --- classification: the remaining signals ------------------------------------

/// NEW: the tag alone is enough, and the tag target is the close commit.
#[test]
fn seal_tagged_cycle_is_finalized() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    finish(dir.path()).expect("finish-cycle 0");

    let close = find_close_commit(&repo, 0);
    let topic = topic_of(dir.path());
    assert_eq!(
        cycle_seal(&topic, &repo, 0).unwrap(),
        CycleSeal::Finalized { tagged: true, close_commit: Some(close) }
    );
    assert_eq!(detect_untagged_finalized_cycle(&topic, &repo).unwrap(), None);
}

/// NEW: files in HEAD plus the (local-only) hash ref and no close commit
/// is Finalized; the hash ref supports the verdict but is not required
/// by the other tests above.
#[test]
fn seal_hash_ref_alone_supports_finalized() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    let topic = topic_of(dir.path());
    let empty: Vec<String> = Vec::new();
    write_cycle_files(
        &topic,
        0,
        WriteArgs {
            next_decision: "decide",
            artifacts: &empty,
            roadmap_refs: &empty,
            outcome: Outcome::Open,
        },
    )
    .unwrap();
    common::commit_workdir(dir.path(), "manual: commit the sealed triple by hand");
    assert_eq!(cycle_seal(&topic, &repo, 0).unwrap(), CycleSeal::CommittedUnsealed);

    let digest = umbod::cycles::compute_cycle_dir_hash(&cycle_dir_path(&topic, 0)).unwrap();
    umbod::cycles::store_cycle_hash_compat(&repo, SLUG, 0, &digest).unwrap();
    assert_eq!(
        cycle_seal(&topic, &repo, 0).unwrap(),
        CycleSeal::Finalized { tagged: false, close_commit: None }
    );
}

/// NEW: a look-alike subject on a commit that lacks the cycle's HANDOFF.md
/// must not vouch for the cycle.
#[test]
fn seal_lookalike_close_subject_without_handoff_is_ignored() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    // Commit an unrelated file under the exact close subject, BEFORE the
    // triple exists in the tree.
    fs::write(dir.path().join("note.md"), "x\n").unwrap();
    common::commit_workdir(dir.path(), &format!("chore({SLUG}): close cycle-000"));
    // Now the triple lands in a commit with a different subject.
    let topic = topic_of(dir.path());
    let empty: Vec<String> = Vec::new();
    write_cycle_files(
        &topic,
        0,
        WriteArgs {
            next_decision: "decide",
            artifacts: &empty,
            roadmap_refs: &empty,
            outcome: Outcome::Open,
        },
    )
    .unwrap();
    common::commit_workdir(dir.path(), "manual: commit the sealed triple by hand");

    assert_eq!(cycle_seal(&topic, &repo, 0).unwrap(), CycleSeal::CommittedUnsealed);
}

// --- lock: a cycle held by an in-flight finish-cycle is not touched ----------

/// Hold the exclusive flock `finish-cycle` takes on
/// `<topic.root>/.umbod/cycle.lock`, as a concurrent run would.
fn hold_cycle_lock(dir: &Path) -> (fs::File, PathBuf) {
    use fs2::FileExt as _;
    let umbod_dir = topic_of(dir).root.join(".umbod");
    fs::create_dir_all(&umbod_dir).unwrap();
    let path = umbod_dir.join("cycle.lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .unwrap();
    file.try_lock_exclusive().expect("test must win the lock");
    (file, path)
}

/// An Open cycle (begin-cycle only) with an authored, uncommitted WORKLOG.
fn open_cycle_project() -> TempDir {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    dir
}

/// NEW: abort-cycle refuses while the cycle lock is held, leaves the
/// authored WORKLOG alone, and works again once the lock is released.
#[test]
fn seal_abort_refuses_while_cycle_lock_held() {
    let dir = open_cycle_project();
    let worklog = cycle_dir_path(&topic_of(dir.path()), 0).join("WORKLOG.md");
    let before = fs::read(&worklog).unwrap();

    let (lock, lock_path) = hold_cycle_lock(dir.path());
    let err = run_abort_cycle(dir.path(), SLUG).unwrap_err();
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("cycle.lock"), "refusal must name the lock; got: {msg}");
    assert!(msg.contains("held by another umbod process"), "got: {msg}");
    assert!(msg.contains("cycle-000 was not touched"), "got: {msg}");
    assert_fact_only(&msg.replace("another umbod process", "another process"));
    assert_eq!(fs::read(&worklog).unwrap(), before, "WORKLOG must be untouched");
    drop(lock);
    let _ = lock_path;

    // Control: with the lock free the same cycle is discarded, so the
    // refusal above was caused by the lock and nothing else.
    run_abort_cycle(dir.path(), SLUG).expect("abort-cycle succeeds once the lock is free");
    assert!(!worklog.exists());
}

/// NEW: `begin-cycle --abort-prior` takes the same lock before deleting.
#[test]
fn seal_abort_prior_refuses_while_cycle_lock_held() {
    let dir = open_cycle_project();
    let worklog = cycle_dir_path(&topic_of(dir.path()), 0).join("WORKLOG.md");
    let before = fs::read(&worklog).unwrap();

    let (lock, _path) = hold_cycle_lock(dir.path());
    let err = begin(dir.path(), false, true).unwrap_err();
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("cycle.lock") && msg.contains("cycle-000 was not touched"), "got: {msg}");
    assert_eq!(fs::read(&worklog).unwrap(), before, "WORKLOG must be untouched");
    drop(lock);

    // Control: lock free, the open cycle is discarded and cycle-000 reopens.
    begin(dir.path(), false, true).expect("--abort-prior succeeds once the lock is free");
}

// --- allocation: a tagged number is never reused -----------------------------

/// NEW: a finished cycle whose directory was deleted and the deletion
/// committed still owns its number (the tag exists), so begin-cycle opens
/// cycle-001 and leaves the tag where it is.
#[test]
fn seal_begin_never_reuses_a_tagged_cycle_number() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG);
    checkout_topic_branch(&repo, SLUG);
    begin(dir.path(), false, false).expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    finish(dir.path()).expect("finish-cycle 0");
    let tag = umbod::git_ops::cycle_tag_name(SLUG, 0);
    let tag_target = repo.find_reference(&format!("refs/tags/{tag}")).unwrap().target().unwrap();

    // finish-cycle also left a local hash ref; drop it so that the tag is
    // the only remaining record of the number (the hash-ref path has its
    // own test below).
    repo.find_reference(&umbod::cycles::cycle_hash_ref_name(SLUG, 0))
        .unwrap()
        .delete()
        .unwrap();

    fs::remove_dir_all(cycle_dir_path(&topic_of(dir.path()), 0)).unwrap();
    common::commit_workdir(dir.path(), "manual: delete the sealed cycle directory");
    ack(dir.path());

    begin(dir.path(), false, false).expect("begin-cycle must open the next number");

    let topic = topic_of(dir.path());
    assert!(cycle_dir_path(&topic, 1).is_dir(), "cycle-001 must exist");
    assert!(!cycle_dir_path(&topic, 0).exists(), "cycle-000 must not be recreated");
    assert_eq!(
        repo.find_reference(&format!("refs/tags/{tag}")).unwrap().target().unwrap(),
        tag_target,
        "the tag must be untouched"
    );
}

/// NEW: the same holds when only the local cycle-hash ref remembers the
/// number (tag absent, as in a tagless clone).
#[test]
fn seal_begin_never_reuses_a_hash_ref_cycle_number() {
    let (dir, _close) = tagless_clone_project();
    let repo = Repository::open(dir.path()).unwrap();
    let topic = topic_of(dir.path());
    let digest = umbod::cycles::compute_cycle_dir_hash(&cycle_dir_path(&topic, 0)).unwrap();
    umbod::cycles::store_cycle_hash_compat(&repo, SLUG, 0, &digest).unwrap();
    fs::remove_dir_all(cycle_dir_path(&topic, 0)).unwrap();
    common::commit_workdir(dir.path(), "manual: delete the sealed cycle directory");
    ack(dir.path());

    begin(dir.path(), false, false).expect("begin-cycle");
    assert!(cycle_dir_path(&topic_of(dir.path()), 1).is_dir(), "cycle-001 must exist");
    assert!(!cycle_dir_path(&topic_of(dir.path()), 0).exists());
}
