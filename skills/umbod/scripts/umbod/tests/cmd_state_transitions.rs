//! Integration tests for `umbod pause/resume/reopen/close` (Step 2 of
//! cmd-pi-lifecycle).
//!
//! Each test arranges a topic by running [`run_init`] in a temp git
//! repo, optionally flips STATUS into a non-default starting state via
//! [`write_status`], then exercises one PI lifecycle command and
//! asserts on the post-state STATUS frontmatter and on the topic
//! branch's commit history.

mod common;

use common::{expect_not_found, expect_refused, expect_schema_invalid};

use std::fs;
use std::path::Path;

use git2::Repository;
use umbod::cli::OutputMode;
use umbod::commands::pi::close::run_close;
use umbod::commands::pi::pause::run_pause;
use umbod::commands::pi::reopen::run_reopen;
use umbod::commands::pi::resume::run_resume;
use umbod::state::{parse_status, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "demo";
const MISSING_TOPIC: &str = "nonexistent-topic";

/// Read the current state from STATUS.md.
fn read_state(worktree: &Path, slug: &str) -> TopicState {
    let status_path = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (fm, _body) = parse_status(&status_path).expect("parse STATUS");
    fm.state
}

// ---------------------------------------------------------------------------
// pause
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_pause_active_to_paused() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    // `run_init` now scaffolds `needs-pi-review`; force `active` since this
    // test's intent is specifically the active-to-paused edge.
    common::force_state(&wt, TOPIC, TopicState::Active);

    run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("pause must succeed from active");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Paused);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): state change active → paused"
    );
}

#[test]
fn cmd_state_transitions_pause_refuses_when_closed() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("UmbodPause") && s.contains("closed"),
        "expected illegal-transition error, got: {s}"
    );
    expect_refused(&err);
}

#[test]
fn cmd_state_transitions_pause_missing_topic_is_not_found() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    let err = run_pause(MISSING_TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    expect_not_found(&err);
}

/// A malformed `STATUS.md` (no YAML frontmatter at all) must exit 2
/// (`E_SCHEMA`), not the generic `E_INTERNAL` fallback. This is a NEW
/// reachable code this leaf exposes: `f690266` deliberately mapped only
/// `StatusError::Io` + `NotFound` for the hand-inlined match this leaf
/// removes, leaving malformed frontmatter on exit 15 in every
/// `state_change`-family command until the exhaustive `From<StatusError>`
/// conversion lands.
#[test]
fn cmd_state_transitions_pause_malformed_status_is_schema_invalid() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    let status_path = wt.join("__threads__").join(TOPIC).join("STATUS.md");
    fs::write(&status_path, "not frontmatter at all\n").unwrap();

    let err = run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    expect_schema_invalid(&err);
}

// ---------------------------------------------------------------------------
// resume
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_resume_paused_to_active() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Paused);

    run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("resume from paused");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): state change paused → active"
    );
}

#[test]
fn cmd_state_transitions_resume_stalled_to_active() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Stalled);

    run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("resume from stalled");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): state change stalled → active"
    );
}

#[test]
fn cmd_state_transitions_resume_refuses_active() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    // Still in Active — resume has no edge from Active.

    let err = run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodResume"),
        "got: {err}"
    );
    expect_refused(&err);
}

#[test]
fn cmd_state_transitions_resume_missing_topic_is_not_found() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    let err = run_resume(MISSING_TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    expect_not_found(&err);
}

// ---------------------------------------------------------------------------
// close
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_close_active_to_closed() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    // `run_init` now scaffolds `needs-pi-review`; force `active` since this
    // test's intent is specifically the active-to-closed edge.
    common::force_state(&wt, TOPIC, TopicState::Active);

    run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("close from active");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): state change active → closed"
    );
}

#[test]
fn cmd_state_transitions_close_paused_to_closed() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Paused);

    run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("close from paused");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
}

#[test]
fn cmd_state_transitions_close_refuses_already_closed() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodClose"),
        "got: {err}"
    );
    expect_refused(&err);
}

#[test]
fn cmd_state_transitions_close_missing_topic_is_not_found() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    let err = run_close(MISSING_TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    expect_not_found(&err);
}

// ---------------------------------------------------------------------------
// reopen
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_reopen_closed_to_active_with_confirm() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Closed);

    run_reopen(TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).expect("reopen with --confirm");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): state change closed → active"
    );
}

#[test]
fn cmd_state_transitions_reopen_without_confirm_refuses() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_reopen(TOPIC, &wt, false, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("--confirm"),
        "expected --confirm hint, got: {err}"
    );
    expect_refused(&err);

    // State must still be Closed — no commit, no flip.
    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
}

#[test]
fn cmd_state_transitions_reopen_refuses_when_active() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    // Still active — reopen has no edge from Active even with --confirm.

    let err = run_reopen(TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodReopen"),
        "got: {err}"
    );
    expect_refused(&err);
}

#[test]
fn cmd_state_transitions_reopen_missing_topic_is_not_found() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    let err = run_reopen(MISSING_TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    expect_not_found(&err);
}

// ---------------------------------------------------------------------------
// commit metadata: state-change commit lives on `main`
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_commit_lands_on_main_branch() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("pause");

    let repo = Repository::open(&wt).unwrap();
    let head = repo.head().unwrap();
    // Post pi_branch_alignment: state-change commits land on `main`
    // (PI lifecycle is a main-branch concern; the runtime owns
    // topic/<slug> for cycle work only).
    assert_eq!(head.shorthand(), Some("main"));

    // The HEAD commit's parent is the scaffold commit, which means the
    // pause commit is exactly the second commit on `main`.
    let head_commit = head.peel_to_commit().unwrap();
    let parents: Vec<_> = head_commit.parents().collect();
    assert_eq!(parents.len(), 1, "pause must be a child of scaffold commit");
    let parent_msg = parents[0].message().unwrap_or("");
    assert!(
        parent_msg.contains("scaffold topic"),
        "parent must be scaffold commit, got: {parent_msg}"
    );

    // `arrange_topic` runs production `run_init`, which plants the
    // `.umbod/` gitignore rule, so the untracked-inclusive form is
    // valid here (see tests/common/cleanliness.rs). `pause` is
    // representative of all four state-change verbs, which share the
    // same single-path-stage shape.
    common::assert_repo_clean_untracked(&repo, "cmd_state_transitions_commit_lands_on_main_branch");
}
