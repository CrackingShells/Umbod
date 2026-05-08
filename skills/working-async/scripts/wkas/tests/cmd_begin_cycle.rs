//! Integration tests for `wkas begin-cycle` (Step 2 of cmd-llm-cycle).
//!
//! Each test plants a synthetic project under `tempdir()` with a
//! `__threads__/<slug>/` topic scaffold and exercises
//! [`run_begin_cycle`] directly. We avoid binary spawning so the test
//! can assert on the structured outcome without parsing stdout.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use wkas::commands::llm::begin_cycle::run_begin_cycle;
use wkas::cycles::{create_cycle_dir, cycle_dir_path, latest_cycle, next_cycle_number};
use wkas::git_ops::{snapshot_ref_name, tag_cycle};
use wkas::state::TopicState;
use wkas::topics::enumerate_topics;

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
}

/// Create branch `topic/<slug>` from current HEAD and switch HEAD onto
/// it. `run_begin_cycle` refuses unless HEAD is on this branch — every
/// happy-path test must invoke this helper after scaffolding.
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

// --- happy path -------------------------------------------------------------

#[test]
fn cmd_begin_cycle_creates_cycle_zero_for_first_cycle_topic() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, false)
        .expect("begin-cycle must succeed");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0));
    assert!(cycle_dir_path(&topic, 0).is_dir());
}

#[test]
fn cmd_begin_cycle_increments_cycle_number_after_finalized_prior() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, true)
        .expect("begin-cycle on cycle 1 must succeed");

    assert_eq!(next_cycle_number(&topic).unwrap(), 2);
}

#[test]
fn cmd_begin_cycle_writes_pi_snapshot_ref() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, false)
        .expect("begin-cycle must succeed");

    let ref_name = snapshot_ref_name("alpha", 0);
    repo.find_reference(&ref_name)
        .expect("snapshot ref must exist after begin-cycle");
}

// --- orphan refusal ---------------------------------------------------------

#[test]
fn cmd_begin_cycle_refuses_on_orphan_without_flags() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    // Plant cycle 0 on disk but never tag it → orphan.
    create_cycle_dir(&topic, 0).unwrap();
    checkout_topic_branch(&repo, "alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, false).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("orphan") && msg.contains("--resume") && msg.contains("--abort-prior"),
        "expected orphan diagnostic with both flag options, got: {msg}"
    );
}

#[test]
fn cmd_begin_cycle_resume_takes_ownership_of_orphan() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let orphan_dir = create_cycle_dir(&topic, 0).unwrap();
    fs::write(orphan_dir.join("scratch.md"), "partial work\n").unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", true, false, false)
        .expect("begin-cycle --resume must succeed");

    // The orphan dir must still exist with its scratch contents.
    assert!(orphan_dir.is_dir());
    assert!(orphan_dir.join("scratch.md").is_file());
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0));
}

#[test]
fn cmd_begin_cycle_abort_prior_discards_orphan_and_starts_fresh() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let orphan_dir = create_cycle_dir(&topic, 0).unwrap();
    fs::write(orphan_dir.join("scratch.md"), "doomed work\n").unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, true, false)
        .expect("begin-cycle --abort-prior must succeed");

    // Orphan scratch was wiped; the cycle-000 dir exists fresh after
    // --abort-prior + re-create with the same number (0 was discarded).
    assert!(orphan_dir.is_dir());
    assert!(
        !orphan_dir.join("scratch.md").exists(),
        "scratch from orphan must be discarded"
    );
    assert!(cycle_dir_path(&topic, 0).is_dir());
}

#[test]
fn cmd_begin_cycle_rejects_resume_and_abort_prior_together() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    let err = run_begin_cycle(dir.path(), "alpha", true, true, false).unwrap_err();
    assert!(
        err.to_string().contains("mutually exclusive"),
        "got: {}",
        err
    );
}

// --- topic missing ----------------------------------------------------------

#[test]
fn cmd_begin_cycle_topic_not_found_errors() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    let err = run_begin_cycle(dir.path(), "ghost", false, false, false).unwrap_err();
    assert!(err.to_string().contains("ghost"));
}

// --- paused / closed safety net (begin-cycle should not refuse here per
// design — the FSM guard lives upstream of LLM cycle commands. We assert the
// command does not block paused topics so future state-aware refusal can be
// added with a clearly-failing test.)
#[test]
fn cmd_begin_cycle_proceeds_on_paused_topic() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    // Manually flip the topic to paused.
    let path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let content = fs::read_to_string(&path).unwrap();
    let modified = content.replace("state: active", "state: paused");
    fs::write(&path, modified).unwrap();
    checkout_topic_branch(&repo, "alpha");

    // The leaf spec doesn't require begin-cycle to refuse paused; the
    // guard happens upstream at wake-time. begin-cycle proceeds.
    run_begin_cycle(dir.path(), "alpha", false, false, false)
        .expect("begin-cycle must not gate on paused state");
    let _ = TopicState::Paused;
}

// --- branch precondition (relocated from former validate check) -------------

#[test]
fn cmd_begin_cycle_refuses_when_head_not_on_topic_branch() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    // HEAD is on `main` (init helper guarantees this). Do NOT check
    // out `topic/alpha` — the precondition must refuse.

    let err = run_begin_cycle(dir.path(), "alpha", false, false, false).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("topic/alpha"),
        "diagnostic must name expected branch: {msg}"
    );
    assert!(
        msg.contains("main"),
        "diagnostic must surface actual branch: {msg}"
    );
}

#[test]
fn cmd_begin_cycle_succeeds_on_topic_branch() {
    // Mirrors `cmd_begin_cycle_creates_cycle_zero_for_first_cycle_topic`
    // but is named to make the precondition's happy-path explicit so a
    // future regression on branch handling fails with a focused name.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, false)
        .expect("begin-cycle must succeed when HEAD is on topic/<slug>");
}
