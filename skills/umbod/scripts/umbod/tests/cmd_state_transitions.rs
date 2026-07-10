//! Integration tests for `umbod pause/resume/reopen/close` (Step 2 of
//! cmd-pi-lifecycle).
//!
//! Each test arranges a topic by running [`run_init`] in a temp git
//! repo, optionally flips STATUS into a non-default starting state via
//! [`write_status`], then exercises one PI lifecycle command and
//! asserts on the post-state STATUS frontmatter and on the topic
//! branch's commit history.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::close::run_close;
use umbod::commands::pi::init::run_init;
use umbod::commands::pi::pause::run_pause;
use umbod::commands::pi::reopen::run_reopen;
use umbod::commands::pi::resume::run_resume;
use umbod::state::{parse_status, write_status, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "demo";

/// Initialise a fresh repo at `dir` with one `main` commit.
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
/// Post-amendment-A1 `umbod init` scaffolds PI files on `main` at
/// `<project_root>/__threads__/<slug>/` and creates the
/// `topic/<slug>` branch from that scaffold commit, but does NOT
/// switch HEAD. The `pi_branch_alignment` leaf locked in the
/// HEAD-on-`main` precondition for every PI state-change command, so
/// the fixture stays on `main`; state-change commits land on `main`
/// rather than `topic/<slug>`.
///
/// Returns `(project_root_tempdir, project_root_path)`. The second
/// value is also the "worktree root" lifecycle commands take as their
/// `worktree_root` argument — the runtime-owned worktree model
/// collapses worktree and project root onto the same path in the
/// post-A1 layout.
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

/// Force the topic's STATUS state to `target` without going through
/// the FSM. Used by tests that need to start from a non-`active`
/// state (e.g. `Paused` for a resume test).
fn force_state(worktree: &Path, slug: &str, target: TopicState) {
    let status_path = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).expect("parse STATUS");
    fm.state = target;
    write_status(&status_path, &fm, &body).expect("write STATUS");
}

/// Read the current state from STATUS.md.
fn read_state(worktree: &Path, slug: &str) -> TopicState {
    let status_path = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (fm, _body) = parse_status(&status_path).expect("parse STATUS");
    fm.state
}

/// Read the topic branch's HEAD commit message.
fn head_commit_message(worktree: &Path) -> String {
    let repo = Repository::open(worktree).unwrap();
    let commit = repo.head().unwrap().peel_to_commit().unwrap();
    commit.message().unwrap_or("").trim().to_owned()
}

// ---------------------------------------------------------------------------
// pause
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_pause_active_to_paused() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    // `run_init` now scaffolds `needs-pi-review`; force `active` since this
    // test's intent is specifically the active-to-paused edge.
    force_state(&wt, TOPIC, TopicState::Active);

    run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("pause must succeed from active");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Paused);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): state change active → paused"
    );
}

#[test]
fn cmd_state_transitions_pause_refuses_when_closed() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("UmbodPause") && s.contains("closed"),
        "expected illegal-transition error, got: {s}"
    );
}

// ---------------------------------------------------------------------------
// resume
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_resume_paused_to_active() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Paused);

    run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("resume from paused");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): state change paused → active"
    );
}

#[test]
fn cmd_state_transitions_resume_stalled_to_active() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Stalled);

    run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("resume from stalled");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): state change stalled → active"
    );
}

#[test]
fn cmd_state_transitions_resume_refuses_active() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    // Still in Active — resume has no edge from Active.

    let err = run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodResume"),
        "got: {err}"
    );
}

// ---------------------------------------------------------------------------
// close
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_close_active_to_closed() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    // `run_init` now scaffolds `needs-pi-review`; force `active` since this
    // test's intent is specifically the active-to-closed edge.
    force_state(&wt, TOPIC, TopicState::Active);

    run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("close from active");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): state change active → closed"
    );
}

#[test]
fn cmd_state_transitions_close_paused_to_closed() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Paused);

    run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect("close from paused");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
}

#[test]
fn cmd_state_transitions_close_refuses_already_closed() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodClose"),
        "got: {err}"
    );
}

// ---------------------------------------------------------------------------
// reopen
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_reopen_closed_to_active_with_confirm() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    run_reopen(TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).expect("reopen with --confirm");

    assert_eq!(read_state(&wt, TOPIC), TopicState::Active);
    assert_eq!(
        head_commit_message(&wt),
        "chore(demo): state change closed → active"
    );
}

#[test]
fn cmd_state_transitions_reopen_without_confirm_refuses() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    force_state(&wt, TOPIC, TopicState::Closed);

    let err = run_reopen(TOPIC, &wt, false, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("--confirm"),
        "expected --confirm hint, got: {err}"
    );

    // State must still be Closed — no commit, no flip.
    assert_eq!(read_state(&wt, TOPIC), TopicState::Closed);
}

#[test]
fn cmd_state_transitions_reopen_refuses_when_active() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };
    // Still active — reopen has no edge from Active even with --confirm.

    let err = run_reopen(TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("UmbodReopen"),
        "got: {err}"
    );
}

// ---------------------------------------------------------------------------
// commit metadata: state-change commit lives on `main`
// ---------------------------------------------------------------------------

#[test]
fn cmd_state_transitions_commit_lands_on_main_branch() {
    let Some((_dir, wt)) = arrange_topic(TOPIC) else { return };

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
}
