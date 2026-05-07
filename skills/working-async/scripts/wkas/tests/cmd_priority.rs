//! Integration tests for `wkas priority` (Step 3 of cmd-pi-lifecycle).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use wkas::cli::PriorityLevel;
use wkas::commands::pi::init::run_init;
use wkas::commands::pi::priority::run_priority;
use wkas::state::{parse_status, write_status, Priority, TopicState};

const TOPIC: &str = "demo";

fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "wkas-test").unwrap();
        cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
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

/// Arrange a topic on `topic/<slug>` checked out in the project root.
///
/// Post-amendment-A1 `wkas init` scaffolds PI files at
/// `<project_root>/__threads__/<slug>/` on `main` and creates the
/// `topic/<slug>` branch from that scaffold commit, but does NOT
/// switch HEAD. Lifecycle commands (priority/pause/resume/close)
/// commit on the current branch, so the test fixture must explicitly
/// check out `topic/<slug>` before driving any state-change command.
/// The runtime owns this checkout step in production; the test
/// emulates it by setting HEAD directly via libgit2.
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
    run_init(slug, dir.path(), false).expect("init");
    // Check out `topic/<slug>` so subsequent state-change commits land
    // on the topic branch, matching what the runtime would do before
    // spawning a cycle agent.
    checkout_topic_branch(dir.path(), slug);
    let project_root = dir.path().to_path_buf();
    Some((dir, project_root))
}

/// Set `HEAD` to `refs/heads/topic/<slug>` and refresh the on-disk
/// index from that ref's tree. Mirrors `git checkout topic/<slug>`
/// without shelling out.
fn checkout_topic_branch(project_root: &Path, slug: &str) {
    let repo = Repository::open(project_root).expect("open project repo");
    let branch_ref = format!("refs/heads/topic/{slug}");
    repo.set_head(&branch_ref).expect("set HEAD to topic branch");
    // Ensure the working tree + on-disk index are aligned with the
    // topic-branch tree (they already are, since `topic/<slug>` was
    // branched off the same scaffold commit `main` currently points at,
    // but a `force` checkout makes the post-condition explicit).
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout topic branch HEAD");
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

    run_priority(TOPIC, &wt, PriorityLevel::High, false).expect("priority high");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): priority normal → high"
    );
}

#[test]
fn cmd_priority_normal_to_low() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };

    run_priority(TOPIC, &wt, PriorityLevel::Low, false).expect("priority low");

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
    run_priority(TOPIC, &wt, PriorityLevel::Normal, false).expect("priority no-op");

    assert_eq!(read_priority(&wt, TOPIC), Priority::Normal);
    // No new commit must have been made.
    assert_eq!(head_commit_message(&wt), before_head);
}

#[test]
fn cmd_priority_refuses_on_closed_topic() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_priority(TOPIC, &wt, PriorityLevel::High, false).unwrap_err();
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

    run_priority(TOPIC, &wt, PriorityLevel::High, false).expect("first");
    run_priority(TOPIC, &wt, PriorityLevel::Low, false).expect("second");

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

    run_priority(TOPIC, &wt, PriorityLevel::High, false).expect("priority on paused");

    assert_eq!(read_priority(&wt, TOPIC), Priority::High);
}
