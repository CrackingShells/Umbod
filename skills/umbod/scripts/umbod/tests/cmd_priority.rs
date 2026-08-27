//! Integration tests for `umbod priority` (Step 3 of cmd-pi-lifecycle).

mod common;

use std::path::Path;

use umbod::cli::{OutputMode, PriorityLevel};
use umbod::commands::pi::priority::run_priority;
use umbod::state::{parse_status, Priority, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "demo";

fn read_priority(worktree: &Path, slug: &str) -> Priority {
    let p = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (fm, _body) = parse_status(&p).unwrap();
    fm.priority
}

#[test]
fn cmd_priority_normal_to_high_writes_status_and_commits() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("priority high");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): priority normal → high"
    );

    // `arrange_topic` runs production `run_init`, which plants the
    // `.umbod/` gitignore rule, so the untracked-inclusive form is
    // valid here (see tests/common/cleanliness.rs).
    let repo = git2::Repository::open(&wt).unwrap();
    common::assert_repo_clean_untracked(&repo, "cmd_priority_normal_to_high_writes_status_and_commits");
}

#[test]
fn cmd_priority_normal_to_low() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::Low, OutputMode::Human, &ColorConfig::disabled()).expect("priority low");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Low);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): priority normal → low"
    );
}

#[test]
fn cmd_priority_idempotent_when_unchanged() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    let before_head = common::head_commit_message(&wt);

    // Topic is created with priority: normal — set to normal again.
    run_priority(TOPIC, &wt, PriorityLevel::Normal, OutputMode::Human, &ColorConfig::disabled()).expect("priority no-op");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Normal);
    // No new commit must have been made.
    assert_eq!(common::head_commit_message(&wt), before_head);
}

#[test]
fn cmd_priority_refuses_on_closed_topic() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("closed"),
        "expected closed-topic refusal, got: {s}"
    );
    common::expect_refused(&err);

    // Priority must not have changed.
    assert_eq!(read_priority(&wt, TOPIC), Priority::Normal);
}

/// `umbod priority` on a topic with no `STATUS.md` must exit 4
/// (`E_NOTFOUND`), not the generic `E_INTERNAL` fallback.
#[test]
fn cmd_priority_missing_topic_is_not_found() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    let err = run_priority(
        "nonexistent-topic",
        &wt,
        PriorityLevel::High,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap_err();
    common::expect_not_found(&err);
}

#[test]
fn cmd_priority_high_to_low_two_step() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("first");
    run_priority(TOPIC, &wt, PriorityLevel::Low, OutputMode::Human, &ColorConfig::disabled()).expect("second");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Low);
    assert_eq!(
        common::head_commit_message(&wt),
        "chore(demo): priority high → low"
    );
}

#[test]
fn cmd_priority_works_when_paused() {
    let Some((_dir, wt)) = common::arrange_topic(TOPIC) else { return };
    common::force_state(&wt, TOPIC, TopicState::Paused);

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("priority on paused");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
}
