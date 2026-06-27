//! Integration tests for `umbod priority` (Step 3 of cmd-pi-lifecycle).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{OutputMode, PriorityLevel};
use umbod::commands::pi::init::run_init;
use umbod::commands::pi::priority::run_priority;
use umbod::state::{parse_status, write_status, Priority, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "demo";

fn init_repo_with_main_commit(dir: &Path) -> Repository {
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
    repo
}

fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// Arrange a topic with `HEAD` on `main` in the project root.
///
/// Post-amendment-A1 `umbod init` scaffolds PI files at
/// `<project_root>/__threads__/<slug>/` on `main` and creates the
/// `topic/<slug>` branch from that scaffold commit, but does NOT
/// switch HEAD. The `pi_branch_alignment` leaf locked in the
/// HEAD-on-`main` precondition for every PI mutating command
/// (priority included), so the fixture stays on `main` — the
/// priority-change commit lands there too.
///
/// Returns `(tempdir, project_root)`. The project root is *also* the
/// "worktree root" the lifecycle commands take as their second
/// argument — the runtime-owned worktree model collapses worktree and
/// project root onto the same path in the post-A1 layout.
fn arrange_topic(slug: &str) -> Option<(tempfile::TempDir, PathBuf)> {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return None;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    run_init(slug, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init");
    let project_root = dir.path().to_path_buf();
    Some((dir, project_root))
}

fn force_state(worktree: &Path, slug: &str, target: TopicState) {
    let p = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (mut fm, body) = parse_status(&p).unwrap();
    fm.state = target;
    write_status(&p, &fm, &body).unwrap();
}

fn read_priority(worktree: &Path, slug: &str) -> Priority {
    let p = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (fm, _body) = parse_status(&p).unwrap();
    fm.priority
}

fn head_commit_message(worktree: &Path) -> String {
    let repo = Repository::open(worktree).unwrap();
    let commit = repo.head().unwrap().peel_to_commit().unwrap();
    commit.message().unwrap_or("").trim().to_owned()
}

#[test]
fn cmd_priority_normal_to_high_writes_status_and_commits() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("priority high");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): priority normal → high"
    );
}

#[test]
fn cmd_priority_normal_to_low() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::Low, OutputMode::Human, &ColorConfig::disabled()).expect("priority low");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Low);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): priority normal → low"
    );
}

#[test]
fn cmd_priority_idempotent_when_unchanged() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    let before_head = head_commit_message(&wt);

    // Topic is created with priority: normal — set to normal again.
    run_priority(TOPIC, &wt, PriorityLevel::Normal, OutputMode::Human, &ColorConfig::disabled()).expect("priority no-op");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Normal);
    // No new commit must have been made.
    assert_eq!(head_commit_message(&wt), before_head);
}

#[test]
fn cmd_priority_refuses_on_closed_topic() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("closed"),
        "expected closed-topic refusal, got: {s}"
    );

    // Priority must not have changed.
    assert_eq!(read_priority(&wt, TOPIC), Priority::Normal);
}

#[test]
fn cmd_priority_high_to_low_two_step() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("first");
    run_priority(TOPIC, &wt, PriorityLevel::Low, OutputMode::Human, &ColorConfig::disabled()).expect("second");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Low);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): priority high → low"
    );
}

#[test]
fn cmd_priority_works_when_paused() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Paused);

    run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("priority on paused");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
}
