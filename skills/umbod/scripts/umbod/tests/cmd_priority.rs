//! Integration tests for `umbod priority` (Step 3 of cmd-pi-lifecycle).

mod common;

use std::process::Command;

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

// ----------------------------------------------------------------------------
// Clap arity — the documented `2 (argument parser)` claim.
//
// Distinct from `E_SCHEMA`, which is also exit 2: clap rejects the value before
// any handler runs, so no `UmbodError` is ever constructed and no
// `error[<code>]:` prefix appears on stderr. That prefix is the only reliable
// discriminator between the two senses of 2 (see `docs/cli.md` §3), so these
// tests assert BOTH the code and the absence of that prefix.
// ----------------------------------------------------------------------------

fn priority_clap_probe(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(common::umbod_bin())
        .arg("priority")
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn cmd_priority_invalid_level_rejected_by_clap() {
    let (code, stderr) = priority_clap_probe(&["alpha", "bogus-level"]);
    assert_eq!(code, Some(2), "clap must reject a <LEVEL> outside high/normal/low; stderr={stderr}");
    assert!(
        !stderr.contains("error[E_"),
        "a clap usage error must NOT carry an error[<code>] prefix — that would mean it \
         reached the UmbodError taxonomy; stderr={stderr}"
    );
}
