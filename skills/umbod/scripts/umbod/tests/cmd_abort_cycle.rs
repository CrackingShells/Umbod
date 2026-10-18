//! Integration tests for `umbod abort-cycle` (Step 4 of cmd-llm-cycle).
//!
//! Each test plants a synthetic project under `tempdir()`, scaffolds a
//! topic, and exercises the abort handler directly. Tests verify the
//! happy path (post-begin-cycle abort), the refusal-on-tagged-cycle
//! path, and that a fresh begin-cycle works after an abort.

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::abort_cycle::run_abort_cycle;
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::cycles::{cycle_dir_path, latest_cycle, next_cycle_number};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

// --- fixtures (mirror cmd_begin_cycle.rs) -----------------------------------

/// NOT moved to `tests/common`: unlike `cmd_show.rs`'s/`cmd_begin_cycle.rs`'s
/// same-named 2-arg helper, this copy ALSO plants `.gitignore` and
/// commits the scaffold (the L3 honesty-gate tests in this file need a
/// committed baseline) — a real behavioural divergence, not just a
/// naming collision, so it stays local rather than being folded into a
/// shared signature.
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
    // Honesty-contract L3 gate: finish-cycle refuses on a tree with
    // untraced non-artifact files. Commit the scaffolded topic and
    // plant the umbod-managed `.gitignore` entries so the fixture
    // matches what `umbod init` would leave in production.
    fs::write(main_root.join(".gitignore"), ".umbod/\n").unwrap();
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .expect("add_all");
    idx.write().expect("write index");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "test: scaffold topic for fixture",
        &tree,
        &parents,
    )
    .expect("commit");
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
/// content, deliberately left UNCOMMITTED. `finish-cycle` now refuses
/// when `WORKLOG.md` is still byte-identical to the begin-cycle
/// template (the unauthored-WORKLOG gate).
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

// --- happy path: abort after begin-cycle ------------------------------------

#[test]
fn cmd_abort_cycle_removes_cycle_dir_after_begin_cycle() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);
    assert!(cycle_dir.is_dir(), "begin-cycle must have created the dir");

    let out = run_abort_cycle(dir.path(), "alpha").expect("abort-cycle must succeed");
    assert_eq!(out.cycle, Some(0));
    assert!(!cycle_dir.exists(), "cycle dir must have been removed");
}

// --- refusal: tagged cycle is finalized -------------------------------------

#[test]
fn cmd_abort_cycle_refuses_on_tagged_cycle() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    // Run finish-cycle (with tag) to finalize cycle-000.
    let args = FinishCycleArgs {
        topic: "alpha".to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "next".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    run_finish_cycle(&args, dir.path()).expect("finish-cycle");

    // abort-cycle must refuse.
    let err = run_abort_cycle(dir.path(), "alpha").unwrap_err();
    let msg = err.to_string();
    // STRENGTHENED: the refusal states the tag as a fact (exists), not a remedy.
    assert!(
        msg.contains("finalized") && msg.contains("cycle/alpha/000 exists"),
        "expected refusal diagnostic naming the existing tag, got: {msg}"
    );
}

// --- subsequent begin-cycle works after abort -------------------------------

#[test]
fn cmd_abort_cycle_then_begin_cycle_succeeds() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 0");
    run_abort_cycle(dir.path(), "alpha").expect("abort-cycle");

    // After abort, the topic has no on-disk cycle.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert_eq!(latest_cycle(&topic).unwrap(), None);
    assert_eq!(next_cycle_number(&topic).unwrap(), 0);

    // A fresh begin-cycle re-allocates cycle-000.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle 1");
    let topic2 = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert_eq!(latest_cycle(&topic2).unwrap(), Some(0));
    assert!(cycle_dir_path(&topic2, 0).is_dir());
}

// --- no-op: abort with nothing to abort -------------------------------------

#[test]
fn cmd_abort_cycle_returns_none_when_no_cycle_present() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    let out = run_abort_cycle(dir.path(), "alpha").expect("abort-cycle no-op");
    assert!(out.cycle.is_none());
    assert!(out.removed_path.is_none());
}

// --- topic missing ----------------------------------------------------------

#[test]
fn cmd_abort_cycle_topic_not_found_errors() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    let err = run_abort_cycle(dir.path(), "ghost").unwrap_err();
    assert!(err.to_string().contains("ghost"));
}

// ---------------------------------------------------------------------------
// Exit-code assertions (umbod-v0-9-2-exit-codes / begin_and_abort_cycle_errors)
// ---------------------------------------------------------------------------
//
// These pin the documented UmbodError variant + exit code for each
// abort-cycle failure condition, per the leaf's Step 1. Must FAIL against
// unfixed code: both sites raise a bare `anyhow!` today, so no
// `UmbodError` is ever in the chain for `expect_*` to find.

#[test]
fn cmd_abort_cycle_unknown_topic_is_not_found() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();

    let err = run_abort_cycle(dir.path(), "ghost").unwrap_err();
    common::expect_not_found(&err);
}

#[test]
fn cmd_abort_cycle_tagged_cycle_is_refused() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    author_worklog(dir.path(), "alpha", 0);

    let args = FinishCycleArgs {
        topic: "alpha".to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "next".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    run_finish_cycle(&args, dir.path()).expect("finish-cycle");

    let err = run_abort_cycle(dir.path(), "alpha").unwrap_err();
    common::expect_refused(&err);
}
