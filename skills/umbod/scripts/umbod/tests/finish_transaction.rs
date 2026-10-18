//! `finish-cycle` transaction semantics (v0.11.0 `finish_cycle_transaction`
//! leaf).
//!
//! `finish-cycle` is a sequence of side effects (write the triple, flip
//! STATUS, close commit, tag, counter, merge-back). A failure part-way
//! must leave a state that a second `finish-cycle` completes without
//! redoing, rewriting or double-counting anything:
//!
//! - a missing tag is created at the close commit and the merge-back
//!   finishes, with HANDOFF/ARTIFACTS/WORKLOG byte- and mode-identical;
//! - the reported outcome and `tagged` come from disk and the tag lookup,
//!   never from the arguments or a constant;
//! - a second run on a fully finalized cycle is a clean no-op;
//! - the stall counter is persisted once per closed cycle, whatever
//!   failed and was retried before it;
//! - a finalized-but-untagged cycle (tagless clone, deleted tag) is never
//!   reclaimed: no rewrite, no chmod, no force-checkout of STATUS.md.
//!
//! Fixtures are file-local copies (see `cmd_finish_cycle.rs`). Topics use
//! `review_cadence: on-milestones` so an `Open` finish leaves the topic
//! `active`.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use git2::{Oid, Repository};
use tempfile::{tempdir, TempDir};
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::cycles::{cycle_dir_path, write_cycle_files, FinishCycleArgs as WriteArgs, Outcome};
use umbod::git_ops::cycle_tag_name;
use umbod::state::{parse_status, read_stall_counter, TopicState};
use umbod::topics::{enumerate_topics, Topic};
use umbod::ux::color::ColorConfig;

const SLUG: &str = "alpha";

// --- fixtures ---------------------------------------------------------------

/// Scaffold `__threads__/<slug>/` on main (cadence `on-milestones`) and
/// commit it together with a `.umbod/` gitignore rule.
fn scaffold_topic_in_main(main_root: &Path, threshold: u32, cadence: &str) {
    let topic_dir = main_root.join("__threads__").join(SLUG);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {SLUG}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: {cadence}\n\
         stall_threshold: {threshold}\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    common::write_gitignore(main_root, &[]);
    common::commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Create `topic/<slug>` from HEAD and switch HEAD onto it.
fn checkout_topic_branch(repo: &Repository) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{SLUG}");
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
    content.push_str("\nAuthored by the finish-transaction fixture.\n");
    fs::write(&path, content).unwrap();
}

fn finish_args(outcome: CycleOutcome, next_decision: &str, no_tag: bool) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: SLUG.to_owned(),
        outcome,
        next_decision: next_decision.to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: (outcome == CycleOutcome::Escalated).then(|| "needs the PI".to_owned()),
        no_tag,
    }
}

/// A project with cycle-000 begun, WORKLOG authored, HEAD on `topic/alpha`
/// (cadence `on-milestones`: an `Open` finish leaves the topic `active`).
fn project_with_open_cycle(threshold: u32) -> (TempDir, Repository) {
    project_with_open_cycle_cadence(threshold, "on-milestones")
}

fn project_with_open_cycle_cadence(threshold: u32, cadence: &str) -> (TempDir, Repository) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), threshold, cadence);
    checkout_topic_branch(&repo);
    run_begin_cycle(dir.path(), SLUG, false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle 0");
    author_worklog(dir.path(), 0);
    (dir, repo)
}

/// Bytes and permission bits of the three per-cycle files.
fn cycle_snapshot(dir: &Path, n: u32) -> Vec<(String, Vec<u8>, u32)> {
    let cycle_dir = cycle_dir_path(&topic_of(dir), n);
    umbod::cycles::CYCLE_FILES
        .iter()
        .map(|name| {
            let path = cycle_dir.join(name);
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{name} unreadable: {e}"));
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            ((*name).to_owned(), bytes, mode)
        })
        .collect()
}

fn tag_target(repo: &Repository, n: u32) -> Option<Oid> {
    repo.find_reference(&format!("refs/tags/{}", cycle_tag_name(SLUG, n)))
        .ok()
        .and_then(|r| r.peel_to_commit().ok())
        .map(|c| c.id())
}

fn branch_tip(repo: &Repository, branch: &str) -> Oid {
    repo.find_reference(&format!("refs/heads/{branch}"))
        .unwrap_or_else(|_| panic!("branch `{branch}` must exist"))
        .peel_to_commit()
        .unwrap()
        .id()
}

/// The `chore(alpha): close cycle-NNN` commit, found by subject over every
/// parent of every commit reachable from any branch.
fn find_close_commit(repo: &Repository, n: u32) -> Oid {
    let want = format!("chore({SLUG}): close cycle-{n:03}");
    let mut walk = repo.revwalk().unwrap();
    walk.push_glob("refs/heads/*").unwrap();
    for oid in walk {
        let oid = oid.unwrap();
        if repo.find_commit(oid).unwrap().summary() == Some(want.as_str()) {
            return oid;
        }
    }
    panic!("close commit `{want}` not found");
}

/// Run the real binary: `finish-cycle alpha --outcome <outcome> ...`.
fn run_binary(dir: &Path, extra: &[&str]) -> std::process::Output {
    Command::new(common::umbod_bin())
        .current_dir(dir)
        .arg("--no-color")
        .arg("finish-cycle")
        .arg(SLUG)
        .args(extra)
        .output()
        .expect("failed to spawn umbod binary")
}

/// One real finished cycle-000 (HEAD back on main), tag deleted: the
/// tagless-clone shape. Returns the close commit.
fn tagless_finished_project() -> (TempDir, Repository, Oid) {
    let (dir, repo) = project_with_open_cycle(3);
    run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("finish-cycle 0");
    let close = tag_target(&repo, 0).expect("tag after a clean finish");
    repo.tag_delete(&cycle_tag_name(SLUG, 0)).expect("delete cycle tag");
    assert_eq!(repo.head().unwrap().shorthand(), Some("main"));
    (dir, repo, close)
}

// --- (a) tag failure: a second run completes the transaction ---------------------

#[test]
fn finish_rerun_completes_missing_tag() {
    let (dir, repo) = project_with_open_cycle(3);
    let main_before = branch_tip(&repo, "main");

    // `refs/tags/cycle/alpha` as a ref makes `refs/tags/cycle/alpha/000`
    // uncreatable (directory/file conflict), so the tag step fails AFTER
    // the close commit.
    let seed = repo.head().unwrap().peel_to_commit().unwrap().id();
    repo.reference("refs/tags/cycle/alpha", seed, false, "test: block the cycle tag")
        .expect("create blocking ref");

    let err = run_finish_cycle(&finish_args(CycleOutcome::Open, "pick the next thing", false), dir.path())
        .expect_err("the tag step must fail");
    assert!(
        format!("{err:#}").contains("tag"),
        "the failure must name the tag step; got: {err:#}"
    );
    let close = find_close_commit(&repo, 0);
    assert_eq!(tag_target(&repo, 0), None, "no tag may exist after the failed run");
    assert_eq!(branch_tip(&repo, "main"), main_before, "merge-back must not have run");
    assert_eq!(
        read_stall_counter(&topic_of(dir.path()).root).unwrap(),
        0,
        "the counter is persisted only once the cycle is sealed (after the tag)"
    );

    repo.find_reference("refs/tags/cycle/alpha")
        .unwrap()
        .delete()
        .expect("remove the blocking ref");
    let before = cycle_snapshot(dir.path(), 0);

    // A different `--next-decision` proves the triple is not rewritten.
    let out = run_finish_cycle(&finish_args(CycleOutcome::Open, "a different decision", false), dir.path())
        .expect("second run must complete the interrupted transaction");

    assert_eq!(tag_target(&repo, 0), Some(close), "tag must be created at the close commit");
    assert!(out.tagged);
    assert_eq!(
        read_stall_counter(&topic_of(dir.path()).root).unwrap(),
        1,
        "the completion run persists the counter its first run staged, once"
    );
    assert_eq!(out.stall_counter, 1);
    let main_after = repo.find_commit(branch_tip(&repo, "main")).unwrap();
    assert_eq!(
        main_after.parent_count(),
        2,
        "merge-back must have produced a merge commit on main"
    );
    assert!(
        repo.graph_descendant_of(main_after.id(), close).unwrap(),
        "main must contain the close commit"
    );
    common::assert_repo_clean_untracked(&repo, "finish-cycle second run after a tag failure");
    assert_eq!(
        cycle_snapshot(dir.path(), 0),
        before,
        "HANDOFF/ARTIFACTS/WORKLOG must be byte- and mode-identical"
    );
}

// --- (b) outcome and `tagged` come from disk ----------------------------------

#[test]
fn finish_rerun_reports_outcome_from_handoff() {
    let (dir, repo) = project_with_open_cycle(3);
    let first = run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", true), dir.path())
        .expect("finish-cycle --no-tag");
    assert!(!first.tagged);
    assert_eq!(tag_target(&repo, 0), None);

    // Same cycle, different --outcome, still --no-tag: HANDOFF says Open and
    // no tag exists, whatever the arguments claim.
    let second = run_finish_cycle(
        &finish_args(CycleOutcome::ProposedResolution, "ignored", true),
        dir.path(),
    )
    .expect("second run on a finalized cycle");
    assert_eq!(second.outcome, CycleOutcome::Open, "outcome must be read from HANDOFF.md");
    assert!(!second.tagged, "`tagged` must reflect the tag lookup, not a constant");
    assert_eq!(tag_target(&repo, 0), None);

    // Without --no-tag the second run creates the tag; the outcome is still
    // HANDOFF's, and `tagged` now reflects the lookup.
    let third = run_finish_cycle(&finish_args(CycleOutcome::BlockedOnQuestions, "ignored", false), dir.path())
        .expect("second run creating the tag");
    assert_eq!(third.outcome, CycleOutcome::Open);
    assert!(third.tagged);
    assert!(tag_target(&repo, 0).is_some());
}

// --- (c) a fully finalized cycle: clean no-op ---------------------------------

#[test]
fn finish_rerun_on_finalized_cycle_is_noop() {
    let (dir, repo) = project_with_open_cycle(3);
    run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("finish-cycle 0");
    let main_tip = branch_tip(&repo, "main");
    let tag_before = tag_target(&repo, 0);
    let before = cycle_snapshot(dir.path(), 0);
    let counter_before = read_stall_counter(&topic_of(dir.path()).root).unwrap();

    let out = run_binary(dir.path(), &["--outcome", "escalated", "--escalation-reason", "x", "--next-decision", "y"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("already finalized"),
        "output must say the cycle is already finalized; stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("outcome=Open"),
        "output must report HANDOFF's outcome, not the argument; stdout={stdout}"
    );
    assert_eq!(branch_tip(&repo, "main"), main_tip, "no new merge commit");
    assert_eq!(tag_target(&repo, 0), tag_before, "tag untouched");
    assert_eq!(cycle_snapshot(dir.path(), 0), before, "triple untouched");
    assert_eq!(
        read_stall_counter(&topic_of(dir.path()).root).unwrap(),
        counter_before,
        "a no-op second run must not touch the stall counter"
    );
    common::assert_repo_clean_untracked(&repo, "finish-cycle second run on a finalized cycle");
}

// --- (d) a failed-then-retried finish counts once -----------------------------

#[test]
fn finish_retry_increments_stall_counter_once() {
    // threshold 2: a double count (2) would flip the topic to `stalled`.
    let (dir, repo) = project_with_open_cycle(2);

    // A held `index.lock` fails the close commit AFTER the counter step.
    let lock = repo.path().join("index.lock");
    fs::write(&lock, b"").unwrap();
    let err = run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect_err("the close commit must fail while index.lock is held");
    assert!(
        format!("{err:#}").contains("close"),
        "the failure must name the close commit; got: {err:#}"
    );
    assert_eq!(tag_target(&repo, 0), None);
    assert_eq!(
        read_stall_counter(&topic_of(dir.path()).root).unwrap(),
        0,
        "a finish that did not close the cycle must not have counted it"
    );
    fs::remove_file(&lock).unwrap();

    let out = run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("retry must succeed");
    let topic = topic_of(dir.path());
    assert_eq!(read_stall_counter(&topic.root).unwrap(), 1, "one closed cycle, one count");
    assert_eq!(out.stall_counter, 1);
    assert!(!out.stalled, "counter 1 < threshold 2 must not stall the topic");
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert_eq!(fm.state, TopicState::Active);
}

// --- F1: a finalized-but-untagged cycle is never reclaimed --------------------

#[test]
fn finish_rerun_on_untagged_finalized_cycle_never_rewrites() {
    let (dir, repo, close) = tagless_finished_project();
    let topic = topic_of(dir.path());
    let before = cycle_snapshot(dir.path(), 0);
    let main_tip = branch_tip(&repo, "main");

    // An uncommitted PI edit of STATUS.md: must survive.
    let status_before = fs::read_to_string(&topic.status_path).unwrap();
    let edited = status_before.replace("priority: normal", "priority: high");
    assert_ne!(edited, status_before, "fixture must actually change STATUS.md");
    fs::write(&topic.status_path, &edited).unwrap();

    let out = run_finish_cycle(&finish_args(CycleOutcome::Open, "second", false), dir.path())
        .expect("second run on a finalized-untagged cycle must complete it");

    assert_eq!(out.outcome, CycleOutcome::Open);
    assert!(out.tagged, "the missing tag was created");
    assert_eq!(tag_target(&repo, 0), Some(close), "tag at the close commit");
    assert_eq!(
        cycle_snapshot(dir.path(), 0),
        before,
        "triple must be byte- and mode-identical (no rewrite, no chmod, no 0666)"
    );
    assert_eq!(
        fs::read_to_string(&topic.status_path).unwrap(),
        edited,
        "an uncommitted PI edit of STATUS.md must survive"
    );
    assert_eq!(branch_tip(&repo, "main"), main_tip, "main already carries the cycle");
}

// --- refusal: committed but never closed --------------------------------------

#[test]
fn finish_rerun_refuses_committed_unsealed_cycle() {
    let (dir, repo) = project_with_open_cycle(3);
    let topic = topic_of(dir.path());
    // HANDOFF/ARTIFACTS hand-committed with no close commit, tag or hash ref.
    write_cycle_files(
        &topic,
        0,
        WriteArgs {
            next_decision: "hand written",
            artifacts: &[],
            roadmap_refs: &[],
            outcome: Outcome::Open,
        },
    )
    .expect("write cycle files");
    common::commit_workdir(dir.path(), "test: hand-commit the triple");
    let before = cycle_snapshot(dir.path(), 0);

    let err = run_finish_cycle(&finish_args(CycleOutcome::Open, "second", false), dir.path())
        .expect_err("a committed-unsealed cycle must be refused");
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(
        msg.contains("cycle-000") && msg.contains(&cycle_tag_name(SLUG, 0)),
        "refusal must name the cycle and the absent tag; got: {msg}"
    );
    for banned in ["umbod ", "--abort", "--resume", "recover", "repair", "re-run"] {
        assert!(!msg.contains(banned), "refusal must state facts only, found `{banned}`: {msg}");
    }
    assert_eq!(cycle_snapshot(dir.path(), 0), before, "nothing rewritten");
    assert_eq!(tag_target(&repo, 0), None, "never tagged");
}

// --- a finalized cycle whose files are gone from the working tree ------------

#[test]
fn finish_on_finalized_cycle_with_missing_files_is_refused_with_facts() {
    for delete_tag in [false, true] {
        let (dir, repo) = project_with_open_cycle(3);
        run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
            .expect("finish-cycle 0");
        if delete_tag {
            repo.tag_delete(&cycle_tag_name(SLUG, 0)).unwrap();
        }
        let tag_before = tag_target(&repo, 0);
        let main_tip = branch_tip(&repo, "main");
        // The sealed files vanish from the working tree; HEAD still has them.
        let cycle_dir = cycle_dir_path(&topic_of(dir.path()), 0);
        for name in ["HANDOFF.md", "ARTIFACTS.md"] {
            fs::remove_file(cycle_dir.join(name)).unwrap();
        }

        let err = run_finish_cycle(&finish_args(CycleOutcome::Open, "second", false), dir.path())
            .expect_err("missing sealed files must be refused");
        common::expect_refused(&err);
        let msg = err.to_string();
        assert!(
            msg.contains("cycle-000")
                && msg.contains("HANDOFF.md")
                && msg.contains("ARTIFACTS.md")
                && msg.contains(&cycle_tag_name(SLUG, 0)),
            "refusal must name the cycle, the tag and the absent files; got: {msg}"
        );
        for banned in ["umbod ", "--abort", "--resume", "recover", "repair", "re-run"] {
            assert!(!msg.contains(banned), "facts only, found `{banned}`: {msg}");
        }
        assert_eq!(tag_target(&repo, 0), tag_before, "no tag created or moved");
        assert_eq!(branch_tip(&repo, "main"), main_tip, "no merge made");
        for name in ["HANDOFF.md", "ARTIFACTS.md"] {
            assert!(!cycle_dir.join(name).exists(), "{name} must not be written back");
        }
    }
}

// --- a PI ack discards a staged counter ---------------------------------------

#[test]
fn finish_completion_ignores_counter_staged_before_a_pi_ack() {
    // per-cycle: the Open finish leaves the topic `needs-pi-review`, so
    // `ack` takes its reset path.
    let (dir, repo) = project_with_open_cycle_cadence(3, "per-cycle");
    let seed = repo.head().unwrap().peel_to_commit().unwrap().id();
    repo.reference("refs/tags/cycle/alpha", seed, false, "test: block the cycle tag")
        .unwrap();
    run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect_err("the tag step must fail");
    repo.find_reference("refs/tags/cycle/alpha").unwrap().delete().unwrap();

    // The PI merges the topic into main by hand, then acknowledges.
    let sig = git2::Signature::now("pi", "pi@invalid.local").unwrap();
    umbod::git_ops::merge_no_ff(
        &repo,
        "topic/alpha",
        "main",
        umbod::git_ops::MergeOptions { ff_when_possible: false, commit_message_template: None },
        &sig,
    )
    .unwrap()
    .expect("clean merge");
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    umbod::commands::pi::ack::run_ack(SLUG, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("ack");
    assert_eq!(read_stall_counter(&topic_of(dir.path()).root).unwrap(), 0);

    let out = run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("completion run");
    assert!(out.tagged);
    assert_eq!(
        read_stall_counter(&topic_of(dir.path()).root).unwrap(),
        0,
        "the PI's reset must not be undone by a value staged before it"
    );
    assert_eq!(out.stall_counter, 0);
}

#[test]
fn staged_counter_for_another_cycle_is_not_applied() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    umbod::state::write_stall_counter(root, 2).unwrap();
    umbod::state::stage_stall_counter(root, 4, 9).unwrap();
    assert_eq!(umbod::state::apply_staged_stall_counter(root, 5).unwrap(), None);
    assert_eq!(read_stall_counter(root).unwrap(), 2, "counter untouched");
    assert_eq!(umbod::state::apply_staged_stall_counter(root, 4).unwrap(), Some(9));
    assert_eq!(read_stall_counter(root).unwrap(), 9);
}

// --- an interrupted Open transaction is reclaimed whole -----------------------

/// Write HANDOFF.md / ARTIFACTS.md as a killed finish would have left them.
fn plant_killed_after_write(dir: &Path) {
    write_cycle_files(
        &topic_of(dir),
        0,
        WriteArgs {
            next_decision: "killed run",
            artifacts: &[],
            roadmap_refs: &[],
            outcome: Outcome::Open,
        },
    )
    .expect("write cycle files");
}

/// As [`plant_killed_after_write`], and `HANDOFF.md` / `ARTIFACTS.md` are
/// staged in the index (killed during close-commit staging).
fn plant_killed_during_staging(dir: &Path, repo: &Repository) {
    plant_killed_after_write(dir);
    let mut index = repo.index().unwrap();
    // The handle's cached index predates the fixture's commits.
    index.read(true).unwrap();
    for name in ["HANDOFF.md", "ARTIFACTS.md"] {
        index
            .add_path(&Path::new("__threads__").join(SLUG).join("cycles/cycle-000").join(name))
            .unwrap();
    }
    // ... and so is the STATUS.md the killed run had already rewritten.
    let topic = topic_of(dir);
    let (mut fm, body) = parse_status(&topic.status_path).unwrap();
    fm.state = TopicState::NeedsPiReview;
    umbod::state::write_status(&topic.status_path, &fm, &body).unwrap();
    index
        .add_path(&Path::new("__threads__").join(SLUG).join("STATUS.md"))
        .unwrap();
    index.write().unwrap();
}

#[test]
fn finish_reclaims_index_entries_of_unlinked_orphans() {
    let (dir, repo) = project_with_open_cycle(3);
    plant_killed_during_staging(dir.path(), &repo);

    let out = run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("the interrupted transaction must be reclaimed, not wedge the L3 gate");
    assert!(out.tagged);
    common::assert_repo_clean_untracked(&repo, "finish-cycle after a kill during staging");
}

#[test]
fn finish_reclaims_stale_status_tmp() {
    let (dir, repo) = project_with_open_cycle(3);
    plant_killed_after_write(dir.path());
    // A kill during the STATUS write leaves the atomic writer's temp file.
    let tmp = topic_of(dir.path()).root.join(".STATUS.md.tmp");
    fs::write(&tmp, "half written").unwrap();

    run_finish_cycle(&finish_args(CycleOutcome::Open, "pi review", false), dir.path())
        .expect("a stale STATUS temp file must not wedge the L3 gate");
    assert!(!tmp.exists(), "the stale temp file must be removed");
    common::assert_repo_clean_untracked(&repo, "finish-cycle after a kill during the STATUS write");
}
