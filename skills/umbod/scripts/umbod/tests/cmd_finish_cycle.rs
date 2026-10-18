//! Integration tests for `umbod finish-cycle` (Step 3 of cmd-llm-cycle).
//!
//! Each test plants a synthetic project under `tempdir()` with a topic
//! scaffold, calls [`run_begin_cycle`] to set up the cycle dir + PI
//! snapshot ref, and then exercises [`run_finish_cycle`] directly.
//! No binary spawning so we can assert on the structured output and
//! on-disk state.

mod common;

use std::process::Command;

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::cycles::{cycle_dir_path, render_worklog_template};
use umbod::git_ops::cycle_tag_name;
use umbod::questions::{apply_mutation, DismissActor, Mutation, MutationContext};
use umbod::state::{parse_status, read_stall_counter, write_status, ReviewCadence, TopicState};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

// --- fixtures ---------------------------------------------------------------
//
// NOT moved to `tests/common`: this 4-arg `scaffold_topic_in_main`
// (cadence + threshold) is functionally identical to
// `worklog_inplace.rs`'s copy (differs only by an explanatory comment)
// but is a different signature from the 2-arg copies elsewhere in the
// suite (`cmd_show.rs`, `cmd_begin_cycle.rs`, ...). The wider
// `scaffold_topic_*` family has 3+ incompatible signatures, so it stays
// put rather than being partially consolidated.

fn scaffold_topic_in_main(main_root: &Path, slug: &str, cadence: &str, threshold: u32) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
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
    // Honesty-contract L3 gate: finish-cycle refuses on a tree with
    // untraced non-artifact files. Commit the scaffolded topic and
    // gitignore the test fixture's scratch files so the tree is clean
    // by the time run_finish_cycle walks the working tree.
    common::write_gitignore(main_root, &["wl.md", "draft.md"]);
    common::commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Create branch `topic/<slug>` from current HEAD and switch HEAD onto
/// it. `run_begin_cycle` refuses unless HEAD is on this branch — every
/// test that drives the LLM cycle pipeline must call this before
/// `run_begin_cycle`.
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite; this file's copy stays
/// put with them — see `cmd_pi_branch_alignment.rs`'s copy for the
/// other two shapes.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    let branch_ref = format!("refs/heads/{branch_name}");
    repo.set_head(&branch_ref).unwrap();
}

/// Author the active cycle's `WORKLOG.md` in place with non-template
/// content, deliberately left UNCOMMITTED.
///
/// `finish-cycle` now refuses when `WORKLOG.md` is still byte-identical
/// to the begin-cycle template (the unauthored-WORKLOG gate); every
/// test that drives `run_begin_cycle` → `run_finish_cycle` on a happy
/// path must call this in between so the gate passes. Leaving the edit
/// uncommitted also exercises the L3 clean-tree gate's exemption for
/// the active cycle's own WORKLOG (only that exact path is exempt).
fn author_worklog(dir: &Path, slug: &str, cycle_n: u32) {
    let topic = enumerate_topics(dir)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .unwrap();
    let worklog_path = cycle_dir_path(&topic, cycle_n).join("WORKLOG.md");
    let mut content = fs::read_to_string(&worklog_path).unwrap_or_default();
    content.push_str("\nAuthored by the test fixture for this cycle.\n");
    fs::write(&worklog_path, content).unwrap();
}

fn finish_args(
    slug: &str,
    outcome: CycleOutcome,
    escalation_reason: Option<&str>,
    no_tag: bool,
) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec!["__reports__/foo.md".to_owned()],
        roadmap_refs: vec![],
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag,
    }
}

// --- happy path: per-cycle cadence + Open outcome → NeedsPiReview -----------

#[test]
fn cmd_finish_cycle_per_cycle_open_flips_needs_pi_review() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    assert_eq!(out.cycle, 0);
    assert_eq!(out.state, TopicState::NeedsPiReview);
    assert!(out.tagged);

    // STATUS frontmatter on disk reflects the flip.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert_eq!(fm.state, TopicState::NeedsPiReview);
    assert_eq!(fm.review_cadence, ReviewCadence::PerCycle);

    // Cycle dir contains the three immutable files.
    let cycle_dir = cycle_dir_path(&topic, 0);
    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        assert!(
            cycle_dir.join(name).is_file(),
            "expected `{name}` under {}",
            cycle_dir.display()
        );
    }
}

// --- proposed-resolution outcome: state + flag flipped ----------------------

#[test]
fn cmd_finish_cycle_proposed_resolution_sets_flag() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args(
        "alpha",
        CycleOutcome::ProposedResolution,
        None,
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert!(fm.proposed_resolution);
    assert_eq!(fm.state, TopicState::NeedsPiReview);
}

// --- blocked-on-questions outcome -------------------------------------------

#[test]
fn cmd_finish_cycle_blocked_on_questions_flips_to_review() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args(
        "alpha",
        CycleOutcome::BlockedOnQuestions,
        None,
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);
}

// --- escalated outcome: requires escalation_reason --------------------------

#[test]
fn cmd_finish_cycle_escalated_requires_escalation_reason() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    let args = finish_args("alpha", CycleOutcome::Escalated, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    assert!(
        err.to_string().contains("escalation"),
        "expected escalation diagnostic, got: {err}"
    );
    common::expect_refused(&err);
}

#[test]
fn cmd_finish_cycle_escalated_records_reason_in_status() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args(
        "alpha",
        CycleOutcome::Escalated,
        Some("promote-to-Code irreversible action"),
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert_eq!(
        fm.escalation_reason.as_deref(),
        Some("promote-to-Code irreversible action")
    );
}

// --- on-milestones cadence --------------------------------------------------

#[test]
fn cmd_finish_cycle_on_milestones_open_keeps_active() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(
        out.state,
        TopicState::Active,
        "on-milestones + Open must leave the topic Active"
    );
}

#[test]
fn cmd_finish_cycle_on_milestones_escalated_flips_to_review() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args(
        "alpha",
        CycleOutcome::Escalated,
        Some("milestone hit"),
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);
}

// --- stall counter ----------------------------------------------------------

#[test]
fn cmd_finish_cycle_stall_counter_increments_on_open_no_signal() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.stall_counter, 1);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let on_disk = read_stall_counter(&topic.root).unwrap();
    assert_eq!(on_disk, 1);
}

#[test]
fn cmd_finish_cycle_stall_counter_resets_on_resolution_signal_then_increments_again() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    let topic_root = dir.path().join("__threads__").join("alpha");

    // Cycle 0: Open + no signal → counter=1.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 0");
    author_worklog(dir.path(), "alpha", 0);
    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out0 = run_finish_cycle(&args, dir.path()).expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);

    // Cycle 1: a content-diff resolution signal (INTENT.md revised after
    // the begin-cycle snapshot) must reset the counter to 0. The edit is
    // committed so the finish-cycle clean-tree guard passes while the
    // content still differs from the begin-cycle snapshot.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 1");
    author_worklog(dir.path(), "alpha", 1);
    fs::write(topic_root.join("INTENT.md"), "# Brief\n\nrevised direction\n").unwrap();
    common::commit_workdir(dir.path(), "pi: revise INTENT");
    let args1 = finish_args("alpha", CycleOutcome::Open, None, false);
    let out1 = run_finish_cycle(&args1, dir.path()).expect("finish-cycle 1");
    assert_eq!(
        out1.stall_counter, 0,
        "resolution-shaped signal must reset the counter"
    );

    // Cycle 2: no signal again → counter climbs back to 1. This is the
    // stall-brake regression: the old `.umbod/ack` marker was never cleared,
    // so once written it reset the counter on EVERY subsequent cycle and the
    // brake could never fire. With the marker retired, a one-time resolution
    // signal does not linger.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 2");
    author_worklog(dir.path(), "alpha", 2);
    let args2 = finish_args("alpha", CycleOutcome::Open, None, false);
    let out2 = run_finish_cycle(&args2, dir.path()).expect("finish-cycle 2");
    assert_eq!(
        out2.stall_counter, 1,
        "a prior reset must be one-time; the counter must resume climbing"
    );
}

// --- ripple-integrity: stall-brake correctness (D5/D6/D13) ------------------
//
// Independent proof (per the ripple-integrity leaf spec) that the primary
// `detect_question_answered` fix actually closes the stall-brake hole: a
// dismissal must never be mistaken for a resolution-shaped signal unless
// it is PI-signed. Both tests share the same mid-stall-count fixture —
// one open SOFT question, one cycle already run to bring the counter to
// 1 — and diverge only on who dismisses it. The question is soft because
// `begin-cycle` refuses a fresh cycle while a hard question is open; the
// dismissal signals are priority-independent, so the property under test
// is unchanged.

#[test]
fn agent_withdraw_does_not_reset_stall_counter() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    let topic_root = dir.path().join("__threads__").join("alpha");
    let questions_path = topic_root.join("QUESTIONS.md");
    fs::write(
        &questions_path,
        "# Questions\n\n## Q-001 does this still block?\n*priority: soft*\n*answer:*\n\n",
    )
    .unwrap();
    common::commit_workdir(dir.path(), "test: seed open soft question");
    checkout_topic_branch(&repo, "alpha");

    // Cycle 0: Open + no signal → counter=1 (the mid-stall baseline).
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 0");
    author_worklog(dir.path(), "alpha", 0);
    let out0 = run_finish_cycle(&finish_args("alpha", CycleOutcome::Open, None, false), dir.path())
        .expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);

    // Cycle 1: the agent withdraws its own still-open hard question
    // between begin-cycle's snapshot and finish-cycle — a bare
    // `Mutation::Dismiss { actor: Agent }`, no answer body. This is
    // exactly the exploit the primary fix closes: before it,
    // `detect_question_answered` keyed off `is_open()` and reported the
    // dismissed-but-unanswered question as `QuestionAnswered`
    // (resolution-shaped), letting an agent reset its own stall brake
    // with `--withdraw`. The counter must instead keep climbing.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 1");
    author_worklog(dir.path(), "alpha", 1);
    apply_mutation(
        &questions_path,
        "Q-001",
        Mutation::Dismiss {
            reason: Some("no longer relevant".to_owned()),
            actor: DismissActor::Agent,
        },
        MutationContext { today: "2026-06-01", cycle: Some(1) },
    )
    .expect("agent withdraw must succeed");
    common::commit_workdir(dir.path(), "agent: withdraw Q-001");
    let out1 = run_finish_cycle(&finish_args("alpha", CycleOutcome::Open, None, false), dir.path())
        .expect("finish-cycle 1");
    assert_eq!(
        out1.stall_counter, 2,
        "an agent withdrawal must NOT reset the stall counter — that would let an \
         agent defeat the brake with its own `--withdraw`, got: {out1:?}",
    );
}

#[test]
fn pi_dismissal_resets_stall_counter() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    let topic_root = dir.path().join("__threads__").join("alpha");
    let questions_path = topic_root.join("QUESTIONS.md");
    fs::write(
        &questions_path,
        "# Questions\n\n## Q-001 does this still block?\n*priority: soft*\n*answer:*\n\n",
    )
    .unwrap();
    common::commit_workdir(dir.path(), "test: seed open soft question");
    checkout_topic_branch(&repo, "alpha");

    // Cycle 0: Open + no signal → counter=1 (the mid-stall baseline).
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 0");
    author_worklog(dir.path(), "alpha", 0);
    let out0 = run_finish_cycle(&finish_args("alpha", CycleOutcome::Open, None, false), dir.path())
        .expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);

    // Cycle 1: the PI dismisses the question outright (not an answer,
    // not an agent action) — this IS resolution-shaped (the positive
    // case `SignalClass::QuestionDismissed` exists for) and must reset
    // the counter, exactly like an answered question or a revised
    // INTENT.md would.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 1");
    author_worklog(dir.path(), "alpha", 1);
    apply_mutation(
        &questions_path,
        "Q-001",
        Mutation::Dismiss {
            reason: Some("moot".to_owned()),
            actor: DismissActor::Pi,
        },
        MutationContext { today: "2026-06-01", cycle: Some(1) },
    )
    .expect("PI dismiss must succeed");
    common::commit_workdir(dir.path(), "pi: dismiss Q-001");
    let out1 = run_finish_cycle(&finish_args("alpha", CycleOutcome::Open, None, false), dir.path())
        .expect("finish-cycle 1");
    assert_eq!(
        out1.stall_counter, 0,
        "a PI dismissal is resolution-shaped and must reset the stall counter, got: {out1:?}",
    );
}

#[test]
fn cmd_finish_cycle_from_non_active_state_refuses() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    // Hand-corrupt STATUS to a non-active state, then attempt to finish.
    // Routing through `can_transition` must refuse rather than silently
    // force-assign — a cycle is only ever finished from `active`. Commit
    // the edit so the finish-cycle clean-tree guard passes and we reach
    // the cadence routing that produces the refusal.
    let status_path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).unwrap();
    fm.state = TopicState::Blocked;
    write_status(&status_path, &fm, &body).unwrap();
    common::commit_workdir(dir.path(), "test: corrupt state to blocked");

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path())
        .expect_err("finish-cycle from a non-active state must refuse");
    let msg = err.to_string();
    assert!(
        msg.contains("active"),
        "refusal should mention the active-start invariant, got: {msg}"
    );
}

// --- atomicity: illegal transition must not orphan cycle files -------------
//
// Bug #2 (N2 atomic_finish_cycle): the pre-fix ordering wrote the
// immutable HANDOFF/ARTIFACTS/WORKLOG triple (chmod 0o444) BEFORE
// validating the STATUS transition via `can_transition`. An illegal
// transition (e.g. finishing from a non-`active` state) then left the
// cycle-dir files behind even though the command returned `Err`, which
// poisoned every retry: the L3 gate refused on the now-untraced files,
// and their read-only bits blocked a plain overwrite. This test pins
// that no cycle files are written when the transition is illegal.

#[test]
fn finish_cycle_illegal_transition_writes_no_files() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    // Hand-corrupt STATUS to a non-active state (blocked), matching the
    // sibling `cmd_finish_cycle_from_non_active_state_refuses` test, but
    // additionally assert on the cycle-dir filesystem state below.
    let status_path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).unwrap();
    fm.state = TopicState::Blocked;
    write_status(&status_path, &fm, &body).unwrap();
    common::commit_workdir(dir.path(), "test: corrupt state to blocked");

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path())
        .expect_err("finish-cycle from a non-active state must refuse");
    assert!(
        err.to_string().contains("active"),
        "refusal should mention the active-start invariant"
    );

    // HANDOFF.md / ARTIFACTS.md must NOT exist: the transition-validation
    // error must fire before write_cycle_files, not after.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    for name in ["HANDOFF.md", "ARTIFACTS.md"] {
        assert!(
            !cycle_dir.join(name).exists(),
            "expected `{name}` to NOT exist under {} after an illegal-transition refusal",
            cycle_dir.display()
        );
    }
    // WORKLOG.md DOES exist — begin-cycle plants a writable template in
    // every fresh cycle dir regardless of what finish-cycle does later —
    // but its content must still be the untouched begin-cycle template,
    // proving finish-cycle's `write_cycle_files` never ran.
    let worklog_content = fs::read_to_string(cycle_dir.join("WORKLOG.md")).expect(
        "WORKLOG.md must exist under the cycle dir (planted by begin-cycle), even after an \
         illegal-transition refusal",
    );
    assert_eq!(
        worklog_content,
        render_worklog_template("alpha", 0),
        "WORKLOG.md must still be the begin-cycle template; write_cycle_files must not have run"
    );
}

#[test]
fn cmd_finish_cycle_counter_threshold_flips_to_stalled() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 2);
    checkout_topic_branch(&repo, "alpha");


    // Cycle 0: Open → counter=1, threshold=2 not yet reached, state stays Active.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 0");
    author_worklog(dir.path(), "alpha", 0);
    let args0 = finish_args("alpha", CycleOutcome::Open, None, false);
    let out0 = run_finish_cycle(&args0, dir.path()).expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);
    assert!(!out0.stalled);
    assert_eq!(out0.state, TopicState::Active);

    // Cycle 1: Open → counter=2 ≥ threshold=2, flip to Stalled.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 1");
    author_worklog(dir.path(), "alpha", 1);
    let args1 = finish_args("alpha", CycleOutcome::Open, None, false);
    let out1 = run_finish_cycle(&args1, dir.path()).expect("finish-cycle 1");
    assert_eq!(out1.stall_counter, 2);
    assert!(out1.stalled);
    assert_eq!(out1.state, TopicState::Stalled);
}

// --- --no-tag suppresses the cycle tag --------------------------------------

#[test]
fn cmd_finish_cycle_no_tag_skips_cycle_tag() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, true);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert!(!out.tagged);

    // Tag must not exist.
    let tag = cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag}");
    assert!(
        repo.find_reference(&tag_ref).is_err(),
        "no cycle tag must exist when --no-tag is set"
    );
}

// --- --artifacts records in ARTIFACTS.md pointer file (no auto-staging) -----

#[test]
fn cmd_finish_cycle_records_artifacts_in_pointer_file() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    // Write a report under `__reports__/alpha/` AND a draft at the
    // project root, then commit them — so the L3 gate is satisfied
    // when we call finish-cycle. The agent is the one committing
    // (honesty mandate); the close commit only records pointers.
    let reports_dir = dir.path().join("__reports__").join("alpha");
    fs::create_dir_all(&reports_dir).unwrap();
    let report_rel = "__reports__/alpha/cycle-000-result.md";
    fs::write(dir.path().join(report_rel), "# cycle report\n").unwrap();
    let draft_rel = "outside/draft.md";
    fs::create_dir(dir.path().join("outside")).unwrap();
    fs::write(dir.path().join(draft_rel), "draft body\n").unwrap();
    common::commit_workdir(dir.path(), "test: pre-commit artifacts before finish-cycle");

    let mut args = finish_args("alpha", CycleOutcome::Open, None, false);
    args.artifacts = vec![report_rel.to_owned(), draft_rel.to_owned()];
    let _out = run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    // ARTIFACTS.md inside the cycle dir lists both paths regardless of
    // whether they live under `__reports__/<slug>/` — `--artifacts` is
    // purely a pointer-recording flag now.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    let artifacts_md = fs::read_to_string(cycle_dir.join("ARTIFACTS.md")).unwrap();
    assert!(
        artifacts_md.contains(report_rel),
        "ARTIFACTS.md must list the report path; got: {artifacts_md}"
    );
    assert!(
        artifacts_md.contains(draft_rel),
        "ARTIFACTS.md must list the foreign-prefix path; got: {artifacts_md}"
    );
}

// --- replay-from-git: checkout the cycle tag → cycle dir reproduced ---------

#[test]
fn cmd_finish_cycle_replay_from_git_via_tag() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert!(out.tagged);

    // Resolve the tag → tree → check three cycle files exist.
    let tag_name = cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag_name}");
    let r = repo.find_reference(&tag_ref).expect("tag must exist");
    let commit = r.peel_to_commit().expect("commit");
    let tree = commit.tree().expect("tree");
    let topic_subtree = tree
        .get_path(Path::new("__threads__/alpha/cycles/cycle-000"))
        .expect("cycle dir tree entry must exist")
        .to_object(&repo)
        .unwrap()
        .into_tree()
        .expect("cycle dir entry must be a tree");
    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        assert!(
            topic_subtree.get_name(name).is_some(),
            "missing `{name}` in tagged tree"
        );
    }
}

// --- L3 honesty-contract gate ---------------------------------------------
//
// `umbod finish-cycle` refuses on a working tree with any uncommitted,
// non-gitignored file. There is no prefix exemption set — the honesty
// mandate requires the agent to commit every artifact, and the gate
// enforces it. The only exempt class is gitignored paths (untracked
// exploratory state the PI deliberately ignored).

#[test]
fn finish_cycle_refuses_with_uncommitted_files() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Untraced file at the project root. Not gitignored → must trip
    // the gate.
    let data_dir = dir.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    fs::write(data_dir.join("foo.txt"), "scratch data the agent forgot to commit").unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("untraced files"),
        "expected L3-gate refusal diagnostic, got: {msg}"
    );
    assert!(
        msg.contains("data/foo.txt"),
        "expected offending path in diagnostic, got: {msg}"
    );
    // STRENGTHENED: facts only (the untraced paths), no instruction.
    assert!(
        !msg.contains("commit them") && !msg.contains("before finish-cycle"),
        "L3 refusal must not prescribe a remedy; got: {msg}"
    );
}

#[test]
fn finish_cycle_refuses_with_uncommitted_under_reports_prefix() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Untraced report under `__reports__/<slug>/`. The prior exemption
    // set carved this prefix out, but the honesty-strict model removes
    // it: the agent commits everything, including reports.
    let reports_dir = dir.path().join("__reports__").join("alpha");
    fs::create_dir_all(&reports_dir).unwrap();
    fs::write(reports_dir.join("03-result.md"), "# cycle report\n").unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("untraced files") && msg.contains("__reports__/alpha/03-result.md"),
        "expected L3-gate refusal naming the report path, got: {msg}"
    );
}

#[test]
fn finish_cycle_refuses_with_uncommitted_under_roadmap_prefix() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Untraced roadmap leaf under `__roadmap__/<slug>/`. The prior
    // exemption (carved out for the planned-but-now-superseded
    // auto-staging of Notice 01) is gone: the agent commits roadmap
    // changes too.
    let roadmap_dir = dir.path().join("__roadmap__").join("alpha");
    fs::create_dir_all(&roadmap_dir).unwrap();
    fs::write(roadmap_dir.join("leaf.md"), "# leaf task\n").unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("untraced files") && msg.contains("__roadmap__/alpha/leaf.md"),
        "expected L3-gate refusal naming the roadmap path, got: {msg}"
    );
}

#[test]
fn finish_cycle_allows_gitignored_files() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    // `wl.md` is in the test fixture's `.gitignore` (see
    // `common::write_gitignore`, called with `&["wl.md", "draft.md"]`
    // below via `scaffold_topic_in_main`). git status with
    // `include_ignored(false)` does not surface it, so the L3 gate must
    // not refuse.
    fs::write(dir.path().join("wl.md"), "untracked but gitignored scratch\n").unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("L3 gate must exempt gitignored files");
}

// --- cycle-boundary merge-back (topic → main) ------------------------------
//
// The Step 3 leaf wires `merge_no_ff(repo, topic, "main", ff=false)` after
// the close commit + tag. These six tests pin: each of the four outcome
// families merges to `main`; conflict refuses cleanly while leaving the
// cycle final on topic; and re-running after the PI resolves the conflict
// completes the merge-back without re-stamping the tag.

/// Resolve `refs/heads/main` to its current tip OID.
fn main_tip(repo: &Repository) -> git2::Oid {
    repo.find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
}

/// Walk `refs/heads/main` from its tip; collect commit summaries until
/// a tagged commit is hit (mirror of "scan the post-cycle main log").
fn main_log_summaries(repo: &Repository) -> Vec<String> {
    let mut walker = repo.revwalk().unwrap();
    walker.push_ref("refs/heads/main").unwrap();
    walker
        .filter_map(|oid| oid.ok())
        .filter_map(|oid| repo.find_commit(oid).ok())
        .map(|c| c.summary().unwrap_or("").to_owned())
        .collect()
}

/// Plant a CONFLICTING commit on `main` against `topic/<slug>` by
/// editing a file that the topic close commit will also touch.
///
/// Caller must be on the topic branch when invoked; this helper
/// temporarily switches HEAD to `main`, commits, then switches HEAD
/// back to the topic branch.
fn plant_conflict_on_main(repo: &Repository, dir: &Path, slug: &str, rel: &str, body: &str) {
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    let p = dir.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&p, body).unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new(rel)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, "main: conflict edit", &tree, &parents)
        .unwrap();

    let topic_ref = format!("refs/heads/topic/{slug}");
    repo.set_head(&topic_ref).unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
}

#[test]
fn finish_cycle_merges_open_outcome_to_main() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let main_before = main_tip(&repo);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must merge to main");

    let main_after = main_tip(&repo);
    assert_ne!(main_before, main_after, "main must have advanced via merge");
    let merge_commit = repo.find_commit(main_after).unwrap();
    assert_eq!(
        merge_commit.parent_count(),
        2,
        "main tip must be a 2-parent merge commit"
    );
    let summaries = main_log_summaries(&repo);
    assert!(
        summaries
            .iter()
            .any(|s| s.contains("close cycle-000") || s.contains("Merge topic/alpha into main")),
        "main log must contain the cycle close or its merge; got: {summaries:?}"
    );

    // `scaffold_topic_in_main` calls `write_gitignore`, so the
    // untracked-inclusive form is valid: this exercises the
    // `merge_no_ff` + `checkout_head` merge-back path, the most
    // intricate commit path in the crate.
    common::assert_repo_clean_untracked(&repo, "finish_cycle_merges_open_outcome_to_main");
}

#[test]
fn finish_cycle_merges_proposed_resolution_to_main() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let main_before = main_tip(&repo);
    let args = finish_args(
        "alpha",
        CycleOutcome::ProposedResolution,
        None,
        false,
    );
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must merge to main");

    let main_after = main_tip(&repo);
    assert_ne!(main_before, main_after);
    assert_eq!(
        repo.find_commit(main_after).unwrap().parent_count(),
        2,
        "main tip must be a 2-parent merge commit"
    );

    // `scaffold_topic_in_main` calls `write_gitignore`, so the
    // untracked-inclusive form is valid.
    common::assert_repo_clean_untracked(&repo, "finish_cycle_merges_proposed_resolution_to_main");
}

#[test]
fn finish_cycle_merges_escalated_to_main() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let main_before = main_tip(&repo);
    let args = finish_args(
        "alpha",
        CycleOutcome::Escalated,
        Some("PI must decide direction"),
        false,
    );
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must merge to main");

    let main_after = main_tip(&repo);
    assert_ne!(main_before, main_after);
    assert_eq!(repo.find_commit(main_after).unwrap().parent_count(), 2);

    // `scaffold_topic_in_main` calls `write_gitignore`, so the
    // untracked-inclusive form is valid.
    common::assert_repo_clean_untracked(&repo, "finish_cycle_merges_escalated_to_main");
}

#[test]
fn finish_cycle_merges_blocked_on_questions_to_main() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let main_before = main_tip(&repo);
    let args = finish_args(
        "alpha",
        CycleOutcome::BlockedOnQuestions,
        None,
        false,
    );
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must merge to main");

    let main_after = main_tip(&repo);
    assert_ne!(main_before, main_after);
    assert_eq!(repo.find_commit(main_after).unwrap().parent_count(), 2);

    // `scaffold_topic_in_main` calls `write_gitignore`, so the
    // untracked-inclusive form is valid.
    common::assert_repo_clean_untracked(&repo, "finish_cycle_merges_blocked_on_questions_to_main");
}

#[test]
fn finish_cycle_refuses_on_merge_conflict_and_preserves_topic_state() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");

    // Seed a tracked file on topic that the close commit will rewrite
    // (via a STATUS edit — but to force a true file-content conflict,
    // we plant `data/shared.txt` on the topic branch and commit it).
    fs::create_dir_all(dir.path().join("data")).unwrap();
    fs::write(dir.path().join("data/shared.txt"), "topic baseline\n").unwrap();
    common::commit_workdir(dir.path(), "test: topic baseline shared.txt");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Plant a CONFLICTING edit on `main` against the file the topic
    // close commit will also touch. We rewrite `data/shared.txt`
    // differently on each side.
    plant_conflict_on_main(&repo, dir.path(), "alpha", "data/shared.txt", "main-side\n");

    // Author WORKLOG.md AFTER the force-checkout dance in
    // `plant_conflict_on_main` (which resets the working tree twice —
    // once onto `main`, once back onto `topic/<slug>` — and would wipe
    // out an in-place edit made beforehand).
    author_worklog(dir.path(), "alpha", 0);

    // On topic, rewrite the same file the OTHER way and commit so the
    // close commit carries the divergence.
    fs::write(dir.path().join("data/shared.txt"), "topic-side\n").unwrap();
    common::commit_workdir(dir.path(), "test: topic-side edit");

    let main_before = main_tip(&repo);
    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("finish-cycle") && msg.contains("conflicts"),
        "expected conflict diagnostic; got: {msg}",
    );
    assert!(
        msg.contains("data/shared.txt"),
        "diagnostic must name conflicting path; got: {msg}",
    );

    // Close commit + tag remain on topic.
    let tag = umbod::git_ops::cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag}");
    assert!(
        repo.find_reference(&tag_ref).is_ok(),
        "cycle tag must remain on topic after conflict refusal"
    );

    // STRENGTHENED: both commit OIDs, and no remedy.
    let close_oid = repo
        .find_reference(&tag_ref)
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert!(
        msg.contains(&close_oid.to_string()),
        "diagnostic must name the close commit {close_oid}; got: {msg}"
    );
    assert!(
        msg.contains(&main_before.to_string()),
        "diagnostic must name the PI branch tip {main_before}; got: {msg}"
    );
    for remedy in ["Resolve", "manually", "re-run", "umbod finish-cycle"] {
        assert!(
            !msg.contains(remedy),
            "conflict diagnostic must not prescribe `{remedy}`; got: {msg}"
        );
    }

    // main has NOT moved.
    let main_after = main_tip(&repo);
    assert_eq!(
        main_before, main_after,
        "main must be untouched when merge-back refuses on conflict"
    );
}

#[test]
fn finish_cycle_resumes_merge_after_pi_resolves_conflict() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");

    // Same conflict setup as the prior test.
    fs::create_dir_all(dir.path().join("data")).unwrap();
    fs::write(dir.path().join("data/shared.txt"), "topic baseline\n").unwrap();
    common::commit_workdir(dir.path(), "test: topic baseline shared.txt");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    plant_conflict_on_main(&repo, dir.path(), "alpha", "data/shared.txt", "main-side\n");
    // Author WORKLOG.md AFTER the force-checkout dance in
    // `plant_conflict_on_main` (see the sibling test's comment for why).
    author_worklog(dir.path(), "alpha", 0);
    fs::write(dir.path().join("data/shared.txt"), "topic-side\n").unwrap();
    common::commit_workdir(dir.path(), "test: topic-side edit");

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    assert!(err.to_string().contains("conflicts"));

    // PI resolves the conflict on `main` by merging topic with a
    // manual conflict resolution — simulated here by switching HEAD
    // to main, picking the "topic-side" content, and creating a
    // 2-parent commit on main that points at both topic-tip and the
    // current main-tip. After this, `topic/alpha` is fully reachable
    // from `main`, so re-running finish-cycle's merge-back should
    // detect a no-op (or fast-forward) and NOT re-stamp the tag.
    let topic_tip = repo
        .find_reference("refs/heads/topic/alpha")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    let main_tip_before_pi = main_tip(&repo);
    {
        repo.set_head("refs/heads/main").unwrap();
        let mut co = git2::build::CheckoutBuilder::new();
        co.force();
        repo.checkout_head(Some(&mut co)).unwrap();
        // Manual resolution: write topic-side and commit a merge.
        fs::write(dir.path().join("data/shared.txt"), "topic-side\n").unwrap();
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("data/shared.txt")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let p1 = repo.find_commit(main_tip_before_pi).unwrap();
        let p2 = repo.find_commit(topic_tip).unwrap();
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            "Manual PI conflict resolution merging topic/alpha",
            &tree,
            &[&p1, &p2],
        )
        .unwrap();
        // Switch HEAD back to topic for finish-cycle re-run.
        repo.set_head("refs/heads/topic/alpha").unwrap();
        let mut co = git2::build::CheckoutBuilder::new();
        co.force();
        repo.checkout_head(Some(&mut co)).unwrap();
    }

    let tag = umbod::git_ops::cycle_tag_name("alpha", 0);
    let tag_ref_path = format!("refs/tags/{tag}");
    let tag_target_before = repo
        .find_reference(&tag_ref_path)
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    let main_tip_after_resolution = main_tip(&repo);

    // Re-run finish-cycle. Re-run safety detects the close commit + tag
    // and jumps straight to the merge-back, which now sees topic as an
    // ancestor of main → NoOp. Must succeed.
    let out2 = run_finish_cycle(&args, dir.path())
        .expect("re-run after PI conflict resolution must succeed");
    assert_eq!(out2.cycle, 0);

    // Regression guard: `resume_merge_back_after_conflict` reads topic's
    // STATUS.md (and the stall counter) from the working tree to rebuild
    // `FinishCycleOutput`. The manual PI resolution commit above was built
    // from `main`'s own tree (plus only the conflicting file) — it does
    // NOT carry topic's close-cycle STATUS.md flip to `NeedsPiReview`, so
    // `main`'s copy of STATUS.md is still the original `active` scaffold
    // value while topic's committed copy is `NeedsPiReview`. The
    // merge-back inside this re-run realigns HEAD (and the working tree)
    // from `topic/alpha` onto `main`, so if the STATUS/stall reads
    // happened AFTER that realignment they would silently pick up main's
    // stale `active` value instead of topic's true closed-cycle state.
    // Asserting the per-cycle cadence's `NeedsPiReview` flip here fails
    // loudly if that read ordering regresses.
    assert_eq!(
        out2.state,
        TopicState::NeedsPiReview,
        "resume path must report topic's true closed-cycle state (per-cycle cadence flips \
         Open to NeedsPiReview), not whatever STATUS.md reads as after HEAD is realigned to main"
    );
    assert!(
        !out2.stalled,
        "cycle 0 with stall_threshold=3 must not be stalled; a wrong (post-realignment) \
         STATUS.md read would not by itself flip this, but pins the same read-ordering \
         invariant as the state assertion above"
    );

    // Tag pointer is UNCHANGED — re-run safety must not re-stamp.
    let tag_target_after = repo
        .find_reference(&tag_ref_path)
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(
        tag_target_before, tag_target_after,
        "re-run must not re-stamp the cycle tag"
    );

    // `main` is unchanged by the re-run (PI already merged manually).
    assert_eq!(
        main_tip_after_resolution,
        main_tip(&repo),
        "merge-back must be a no-op when topic is already on main"
    );
}

// ---------------------------------------------------------------------------
// Step 2 addition: configurable working branch for cycle merge-back
// ---------------------------------------------------------------------------

/// Resolve the tip OID of a named local branch.
fn branch_tip(repo: &Repository, branch: &str) -> git2::Oid {
    repo.find_reference(&format!("refs/heads/{branch}"))
        .unwrap_or_else(|_| panic!("branch `{branch}` must exist"))
        .peel_to_commit()
        .unwrap()
        .id()
}

/// With `umbod.pi.branch = dev`, `finish-cycle` merges the topic BACK INTO
/// `dev` (not `main`).
///
/// Setup:
/// 1. Repo with initial commit. `umbod.pi.branch = dev`.
/// 2. Create `dev` branch at the initial tip.
/// 3. Scaffold topic and commit the scaffold ON `dev`.
/// 4. Create `topic/alpha` from `dev`'s tip, switch HEAD to it.
/// 5. Run `begin-cycle` (which syncs from `dev`).
/// 6. Run `finish-cycle`.
///
/// Asserts:
/// - `dev`'s tip advanced (a merge commit was made on `dev`).
/// - `dev`'s new tip is a 2-parent merge commit.
/// - `main` is UNCHANGED (the merge went to `dev`, not `main`).
#[test]
fn finish_cycle_merges_back_to_configured_branch() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    // Configure working branch to `dev` and create the `dev` branch from the
    // initial commit so we can scaffold the topic there.
    repo.config()
        .expect("config")
        .set_str("umbod.pi.branch", "dev")
        .expect("set umbod.pi.branch");
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("dev", &head_commit, false).unwrap();
    }

    // Switch HEAD to `dev` and scaffold the topic there (scaffold_topic_in_main
    // uses `dir.path()` as the worktree root; the branch HEAD is what matters).
    repo.set_head("refs/heads/dev").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);

    // `scaffold_topic_in_main` commits the scaffold; after it, `dev` has
    // the topic files. Create `topic/alpha` from `dev`'s current tip and
    // switch to it.
    checkout_topic_branch(&repo, "alpha");

    let main_before = branch_tip(&repo, "main");
    let dev_before = branch_tip(&repo, "dev");

    // Drive the full begin → finish pipeline.
    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    // `dev` must have advanced to a 2-parent merge commit.
    let dev_after = branch_tip(&repo, "dev");
    assert_ne!(dev_before, dev_after, "dev must have advanced via merge-back");
    let merge_commit = repo.find_commit(dev_after).unwrap();
    assert_eq!(
        merge_commit.parent_count(),
        2,
        "dev tip must be a 2-parent merge commit after finish-cycle"
    );

    // `main` must be UNCHANGED — the merge went to `dev`, not `main`.
    assert_eq!(
        main_before,
        branch_tip(&repo, "main"),
        "main must not move when umbod.pi.branch = dev and finish-cycle merges to dev"
    );
}

// ---------------------------------------------------------------------------
// HEAD realignment after finish-cycle (regression suite)
// ---------------------------------------------------------------------------
//
// `finish-cycle` runs with HEAD on `topic/<slug>` throughout (begin-cycle
// checked it out; nothing checks the PI branch back out mid-cycle). Before
// the realignment fix, a successful merge-back left the PI branch ref
// advanced but HEAD still pointed at `topic/<slug>` — silently tripping
// `assert_head_on_working_branch` on the very next PI-side command. These
// two tests pin `repo.head().shorthand()` directly after
// `run_finish_cycle`, following the idiom at
// `cmd_begin_cycle_auto_checks_out_topic_branch`
// (`tests/cmd_begin_cycle.rs:319`): capture HEAD's shorthand is asserted
// AFTER the command, not before/after diffed, because the fixture always
// starts on `topic/<slug>` by construction (`checkout_topic_branch`) — the
// interesting assertion is purely the post-state.
//
// Both tests fail if `realign_head_to_pi_branch` (called from all three
// success arms of `merge_back_to_pi_branch_or_refuse` in
// `src/commands/llm/finish_cycle.rs`) is reverted: HEAD would still read
// `topic/alpha` afterward instead of the PI branch.

#[test]
fn finish_cycle_leaves_head_on_default_main() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "HEAD must be realigned to `main` (the default PI branch) after a closed cycle"
    );
}

#[test]
fn finish_cycle_leaves_head_on_configured_branch() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    // Configure working branch to `dev`, mirroring
    // `finish_cycle_merges_back_to_configured_branch` above.
    repo.config()
        .expect("config")
        .set_str("umbod.pi.branch", "dev")
        .expect("set umbod.pi.branch");
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("dev", &head_commit, false).unwrap();
    }
    repo.set_head("refs/heads/dev").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("dev"),
        "HEAD must be realigned to `dev` (the configured umbod.pi.branch) after a closed cycle"
    );
}

// ---------------------------------------------------------------------------
// Atomicity: pre-tag orphan reclaim + tagged-cycle exclusion
// ---------------------------------------------------------------------------
//
// Bug #2 (N2 atomic_finish_cycle), second failure window: if a prior
// `umbod finish-cycle` run got as far as `write_cycle_files` (chmod
// 0o444 triple) but crashed or refused before the close commit + tag
// were stamped, the cycle dir is a "pre-tag orphan" — its read-only
// files block a plain overwrite AND the L3 gate refuses on any
// untraced STATUS edit that a crash might have left behind. A retry
// must auto-reclaim: unlink the stale triple (keeping the dir) and, if
// STATUS.md diverged from HEAD's committed copy, restore it before
// re-validating the transition.

/// Pre-create `cycles/cycle-NNN/` under `topic_root` with the three
/// cycle files chmod `0o444`, containing placeholder ("stale") content
/// distinguishable from what a fresh `finish-cycle` run would write.
/// Mirrors the on-disk shape left behind by a `write_cycle_files` call
/// that never reached the close-commit + tag step.
fn plant_pretag_orphan_cycle_dir(topic_root: &Path, cycle_n: u32) {
    use std::os::unix::fs::PermissionsExt as _;

    let cycle_dir = topic_root
        .join("cycles")
        .join(format!("cycle-{cycle_n:03}"));
    fs::create_dir_all(&cycle_dir).unwrap();
    for (name, stale_body) in [
        ("HANDOFF.md", "---\nstale: true\n---\nSTALE HANDOFF\n"),
        ("ARTIFACTS.md", "STALE ARTIFACTS\n"),
        ("WORKLOG.md", "STALE WORKLOG\n"),
    ] {
        let p = cycle_dir.join(name);
        fs::write(&p, stale_body).unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o444);
        fs::set_permissions(&p, perms).unwrap();
    }
}

// --- (a) pre-tag orphan: HANDOFF/ARTIFACTS rewritten, WORKLOG preserved -----
//
// HANDOFF.md and ARTIFACTS.md are `finish-cycle`-synthesized: reclaim
// unlinks the stale placeholders and `write_cycle_files` regenerates
// them fresh. WORKLOG.md is different — it is authored by the agent in
// place and `write_cycle_files` only seals it (verifies + chmods
// read-only) without ever rewriting its bytes. Reclaim must therefore
// leave WORKLOG.md's content exactly as found (here, the "STALE
// WORKLOG" placeholder planted by the fixture stands in for whatever
// the agent last wrote): restoring/unlinking it, as a prior
// implementation did, would silently discard the agent's authored
// narrative on every crash-retry.

#[test]
fn finish_cycle_reclaims_pre_tag_orphan() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Simulate a prior finish-cycle that wrote the read-only triple but
    // never reached the close commit / tag. STATUS stays `active`
    // (committed) — no crash-recovery STATUS divergence in this test.
    let topic_root = dir.path().join("__threads__").join("alpha");
    plant_pretag_orphan_cycle_dir(&topic_root, 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path())
        .expect("finish-cycle must reclaim a pre-tag orphan and succeed");
    assert_eq!(out.cycle, 0);

    // HANDOFF.md / ARTIFACTS.md must have been REWRITTEN with fresh
    // content — not left at their stale, read-only placeholder bodies.
    // This proves the 0o444 bits were defeated by the reclaim path, not
    // merely that the command returned Ok.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    let handoff = fs::read_to_string(cycle_dir.join("HANDOFF.md")).unwrap();
    assert!(
        !handoff.contains("STALE HANDOFF"),
        "expected fresh HANDOFF.md content, got stale placeholder: {handoff}"
    );
    assert!(
        handoff.contains("pick the next thing"),
        "expected fresh HANDOFF.md to contain the real next_decision, got: {handoff}"
    );
    let artifacts = fs::read_to_string(cycle_dir.join("ARTIFACTS.md")).unwrap();
    assert!(
        !artifacts.contains("STALE ARTIFACTS"),
        "expected fresh ARTIFACTS.md content, got stale placeholder: {artifacts}"
    );
    // WORKLOG.md must be PRESERVED as-is — reclaim never deletes or
    // restores it, only relaxes its read-only bit so `write_cycle_files`
    // can re-verify and re-seal the exact same bytes.
    let worklog_md = fs::read_to_string(cycle_dir.join("WORKLOG.md")).unwrap();
    assert!(
        worklog_md.contains("STALE WORKLOG"),
        "reclaim must preserve the authored WORKLOG.md content untouched, got: {worklog_md}"
    );
}

// --- (b) pre-tag orphan + uncommitted STATUS crash is reclaimed -------------

#[test]
fn finish_cycle_reclaims_uncommitted_status_crash() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Simulate a prior finish-cycle that wrote the read-only triple AND
    // got as far as mutating STATUS.md in-place before crashing — i.e.
    // the STATUS write landed on disk but was never committed. HEAD's
    // committed STATUS.md is still `active`; the working-tree copy is
    // left flipped to `needs-pi-review`, which is exactly the kind of
    // untraced modification the L3 gate would otherwise refuse on.
    let topic_root = dir.path().join("__threads__").join("alpha");
    plant_pretag_orphan_cycle_dir(&topic_root, 0);
    let status_path = topic_root.join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).unwrap();
    assert_eq!(fm.state, TopicState::Active, "precondition: HEAD STATUS is active");
    fm.state = TopicState::NeedsPiReview;
    write_status(&status_path, &fm, &body).unwrap();
    // Deliberately NOT committed — this is the crash artifact under test.

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect(
        "finish-cycle must reclaim a pre-tag orphan even when STATUS.md was left \
         modified-uncommitted by the crashed prior run",
    );
    assert_eq!(out.cycle, 0);
}

// --- (c) a fully tagged cycle must NOT be reclaimed -------------------------

#[test]
fn finish_cycle_does_not_reclaim_tagged_cycle() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed and tag cycle 0");

    // The cycle is now fully tagged + closed. Snapshot the finalized
    // file contents and permissions.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    let handoff_before = fs::read_to_string(cycle_dir.join("HANDOFF.md")).unwrap();

    // Re-running finish-cycle now must take the EXISTING `re_run_safety`
    // resume path (close commit + tag both exist), not the pre-tag
    // orphan reclaim path — the finalized files must be left untouched.
    let out2 = run_finish_cycle(&args, dir.path())
        .expect("re-run on an already-tagged cycle must take the resume path and succeed");
    assert_eq!(out2.cycle, 0);

    let handoff_after = fs::read_to_string(cycle_dir.join("HANDOFF.md")).unwrap();
    assert_eq!(
        handoff_before, handoff_after,
        "a tagged cycle's HANDOFF.md must be untouched by a re-run"
    );
}

// ---------------------------------------------------------------------------
// Exit-code assertions (umbod-v0-9-2-exit-codes / finish_cycle_errors)
// ---------------------------------------------------------------------------
//
// These pin the documented UmbodError variant + exit code for each
// finish-cycle failure condition, per the leaf's Step 1. Existing tests
// above assert message content only (`cmd_finish_cycle_escalated_requires_
// escalation_reason` now also asserts the exit code in place, per the
// "repurpose over add" convention). Each new test here must FAIL against
// unfixed code (today every one of these sites raises a bare `anyhow!` or
// discards a typed domain error via `?`'s blanket `From<E> for
// anyhow::Error`, so no `UmbodError` is ever in the chain for `expect_*`
// to find).

#[test]
fn cmd_finish_cycle_unknown_topic_is_not_found() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);

    let args = finish_args("ghost", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    common::expect_not_found(&err);
}

#[test]
fn cmd_finish_cycle_no_cycle_directory_is_not_found() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    // Deliberately never call `run_begin_cycle`: no `cycles/cycle-000/`
    // directory exists on disk, so `latest_cycle` returns `None` before
    // the L3 gate or the flock are ever reached.

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    common::expect_not_found(&err);
    // STRENGTHENED: the fact, not an instruction.
    let msg = err.to_string();
    assert!(
        msg.contains("no cycle directory exists for topic `alpha`") && !msg.contains("begin-cycle"),
        "expected a fact-only message; got: {msg}"
    );
}

/// Missing/unreadable `STATUS.md` surfaces as `NotFound` via the
/// `enumerate_topics` conversion (near line 205), NOT via either of the
/// two `parse_status` call sites the leaf spec names (near lines 334 and
/// 710).
///
/// Both of those sites re-read `topic.status_path` — the EXACT path
/// `enumerate_topics` already parsed successfully moments earlier in the
/// SAME invocation, with nothing in between that writes to it (unlike
/// `begin-cycle`, which runs a cycle-boundary sync — a real working-tree
/// checkout — between its own `enumerate_topics` call and its own
/// `parse_status` call, which is precisely what lets
/// `cmd_begin_cycle_missing_status_after_sync_is_not_found` reach that
/// site honestly). `finish-cycle` has no analogous mutator anywhere
/// between its `enumerate_topics` call and either `parse_status` call:
/// checked exhaustively, lines 194–333 touch `status_path` nowhere except
/// the line-334 read itself, and `resume_merge_back_after_conflict`
/// (line 710) is likewise only ever reached AFTER this same invocation's
/// `enumerate_topics` has already parsed the same file. Both sites are
/// therefore converted (per Step 3) for defensive correctness, but appear
/// unreachable via any deterministic, non-racy test — see the Progress
/// note for this leaf.
#[test]
fn cmd_finish_cycle_missing_status_is_not_found() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);

    // Delete STATUS.md before finish-cycle ever runs `enumerate_topics`.
    // No commit needed: `enumerate_topics` is the second statement in
    // `run_finish_cycle_as` (right after the escalation-reason check),
    // long before the L3 clean-tree gate, so an uncommitted deletion
    // trips this conversion first rather than being caught as a
    // `Refused` untraced-file offender.
    let status_path = dir.path().join("__threads__/alpha/STATUS.md");
    fs::remove_file(&status_path).unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    common::expect_not_found(&err);
}

/// The per-topic flock is real OS advisory locking (`fs2`/`flock(2)`),
/// associated with the *open file description* rather than the process —
/// on this platform (confirmed empirically before writing this test), a
/// second, independently-`open()`ed handle to the SAME lock path
/// conflicts with a held exclusive lock even within a single process.
/// That makes "another `umbod` process is running" deterministically
/// reproducible WITHOUT spawning a second process or a background
/// thread: this test just opens+locks the exact path
/// `acquire_cycle_lock` will use, holds it live across the
/// `run_finish_cycle` call, and drops it only once the assertion is
/// done. This can fail (if locking regresses to non-exclusive, or the
/// site regresses back to an untyped `anyhow!`), so it is not the "test
/// that cannot fail" the leaf spec warns against — no unit-testing
/// fallback was needed.
#[test]
fn finish_cycle_flock_contention_is_refused() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    // Pre-create and hold the exact lock file `acquire_cycle_lock` will
    // try to open, mirroring its own path construction
    // (`<topic.root>/.umbod/cycle.lock`).
    let lock_dir = dir.path().join("__threads__").join("alpha").join(".umbod");
    fs::create_dir_all(&lock_dir).unwrap();
    let lock_path = lock_dir.join("cycle.lock");
    let held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(&lock_path)
        .unwrap();
    {
        use fs2::FileExt as _;
        held.lock_exclusive().unwrap();
    }

    // No `author_worklog` needed: flock acquisition happens before the
    // unauthored-WORKLOG gate check, so the run must fail here first.
    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    common::expect_refused(&err);
    assert!(
        err.to_string().contains("another `umbod` process is running"),
        "expected the flock-contention diagnostic, got: {err}"
    );

    drop(held);
}

// ----------------------------------------------------------------------------
// Clap arity — the documented `2 (argument parser)` claim.
//
// Distinct from `E_SCHEMA`, which is also exit 2: clap rejects the value before
// any handler runs, so no `UmbodError` is ever constructed and no
// `error[<code>]:` prefix appears on stderr. That prefix is the only reliable
// discriminator between the two senses of 2 (see `docs/cli.md` §3), so these
// tests assert BOTH the code and the absence of that prefix.
// ----------------------------------------------------------------------------

fn finish_cycle_clap_probe(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(common::umbod_bin())
        .arg("finish-cycle")
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn cmd_finish_cycle_invalid_outcome_rejected_by_clap() {
    let (code, stderr) = finish_cycle_clap_probe(&["alpha", "--outcome", "bogus-outcome"]);
    assert_eq!(code, Some(2), "clap must reject an unknown --outcome value; stderr={stderr}");
    assert!(
        !stderr.contains("error[E_"),
        "a clap usage error must NOT carry an error[<code>] prefix — that would mean it \
         reached the UmbodError taxonomy; stderr={stderr}"
    );
}
