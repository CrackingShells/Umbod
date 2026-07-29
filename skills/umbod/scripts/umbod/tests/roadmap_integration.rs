//! Integration tests for `src/integration/roadmap.rs`.
//!
//! Each test stands up a synthetic project with both
//! `__threads__/test-topic/` (scaffolded via [`run_init`] →
//! [`run_begin_cycle`]) and `__roadmap__/test-topic/` (created via the
//! real `dirtree-rdm.sh` subprocess). The leaf path becomes the
//! `roadmap_ref` we forward to [`run_finish_cycle`], and after the
//! finish-cycle we read the post-state via `dirtree-rdm.sh status` to
//! assert the wiring landed the right value.
//!
//! Tests are `#[cfg_attr(not(unix), ignore)]` because the script is a
//! shell entry point. Tests skip gracefully (with a `note:` print) when
//! `dirtree-rdm.sh` is absent — same pattern used for `precommit_e2e`.

#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::init::run_init;
use umbod::integration::roadmap::topic_has_roadmap;
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "test-topic";

// ---------------------------------------------------------------------------
// Skip-when-not-installed gate
// ---------------------------------------------------------------------------

/// Resolve `$HOME/.claude/skills/managing-roadmaps/scripts/dirtree-rdm.sh`.
///
/// Returns `None` when `HOME` is unset or the script is absent; tests
/// short-circuit with a `note:` print in that case so a fresh-clone CI
/// run does not turn into a red square.
fn dirtree_rdm_script() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home)
        .join(".claude")
        .join("skills")
        .join("managing-roadmaps")
        .join("scripts")
        .join("dirtree-rdm.sh");
    p.is_file().then_some(p)
}

/// Skip the test body when `dirtree-rdm.sh` is unavailable. Returns
/// the script path on success; prints a `note:` and returns `None`
/// when the script is missing so the test reads as `ok` (not `failed`).
macro_rules! skip_unless_dirtree_rdm {
    () => {{
        match dirtree_rdm_script() {
            Some(p) => p,
            None => {
                eprintln!(
                    "note: dirtree-rdm.sh not installed at $HOME/.claude/skills/managing-roadmaps/scripts/; skipping"
                );
                return;
            }
        }
    }};
}

// ---------------------------------------------------------------------------
// Fixture builders
// ---------------------------------------------------------------------------

/// Bootstrap `__roadmap__/<TOPIC>/` via real `dirtree-rdm.sh init`.
///
/// `dirtree-rdm init` refuses to create `<parent>/<campaign>/` when
/// `<parent>` is missing, so we pre-create `__roadmap__/`.
fn dirtree_init_topic_roadmap(script: &Path, project_root: &Path) {
    fs::create_dir_all(project_root.join("__roadmap__")).unwrap();
    let out = Command::new("bash")
        .arg(script)
        .arg("init")
        .arg(format!("__roadmap__/{TOPIC}"))
        .current_dir(project_root)
        .output()
        .expect("spawn dirtree-rdm.sh init");
    assert!(
        out.status.success(),
        "dirtree-rdm.sh init failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Add a leaf node under the topic roadmap. Returns the leaf's path
/// relative to `project_root` (the value we hand to `--roadmap-refs`).
fn dirtree_add_leaf(script: &Path, project_root: &Path, leaf_name: &str) -> String {
    let leaf_rel = format!("__roadmap__/{TOPIC}/{leaf_name}.md");
    let out = Command::new("bash")
        .arg(script)
        .arg("add")
        .arg(&leaf_rel)
        .arg("--type")
        .arg("leaf")
        .arg("--title")
        .arg(leaf_name)
        .current_dir(project_root)
        .output()
        .expect("spawn dirtree-rdm.sh add");
    assert!(
        out.status.success(),
        "dirtree-rdm.sh add failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    leaf_rel
}

/// Read a node's current status via `dirtree-rdm.sh status`. The
/// script's stdout shape is `<name> <status>` (whitespace-separated);
/// we take the last whitespace-delimited token and lower-case it so the
/// assertion is forgiving of formatting drift.
fn dirtree_status_of(script: &Path, project_root: &Path, node_path: &str) -> String {
    let out = Command::new("bash")
        .arg(script)
        .arg("status")
        .arg(node_path)
        .current_dir(project_root)
        .output()
        .expect("spawn dirtree-rdm.sh status");
    assert!(
        out.status.success(),
        "dirtree-rdm.sh status failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout);
    s.split_whitespace()
        .last()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Build a [`FinishCycleArgs`] for the test topic.
///
/// `begin-cycle` already planted a writable in-place WORKLOG.md
/// template in cycle-000's dir; `finish-cycle` now refuses unless it
/// has been authored (the unauthored-WORKLOG gate), so this appends a
/// non-template line before returning the args every call site uses to
/// close cycle-000.
fn finish_args(
    dir: &Path,
    outcome: CycleOutcome,
    roadmap_refs: Vec<String>,
    escalation_reason: Option<&str>,
) -> FinishCycleArgs {
    let worklog_path = dir
        .join("__threads__")
        .join(TOPIC)
        .join("cycles")
        .join("cycle-000")
        .join("WORKLOG.md");
    let mut worklog_content = fs::read_to_string(&worklog_path).unwrap_or_default();
    worklog_content.push_str("\nAuthored by the test fixture for this cycle.\n");
    fs::write(&worklog_path, worklog_content).unwrap();

    FinishCycleArgs {
        topic: TOPIC.to_owned(),
        outcome,
        next_decision: "next".to_owned(),
        artifacts: vec![],
        roadmap_refs,
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag: false,
    }
}

// Post-amendment-A1 `umbod init` already writes the four PI files into
// `<project_root>/__threads__/<TOPIC>/` and commits them on `main`, so
// begin-cycle's snapshot capture finds them in the index without any
// extra staging step. The pre-A1 `copy_topic_to_main` helper (which
// copied files out of `.umbod/worktrees/<TOPIC>/`) was a no-op in the
// post-A1 layout and has been removed; tests call `run_begin_cycle`
// directly after `run_init`.

/// Switch HEAD onto the `topic/<TOPIC>` branch `umbod init` already
/// created from the scaffold commit. `run_begin_cycle` refuses unless
/// HEAD is on this branch (precondition relocated from the former
/// `umbod validate` branch-alignment check).
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite; this file's copy stays
/// put with them — see `cmd_pi_branch_alignment.rs`'s copy for the
/// other two shapes.
fn checkout_topic_branch(project_root: &Path) {
    let repo = Repository::open(project_root).expect("open project repo");
    let branch_ref = format!("refs/heads/topic/{TOPIC}");
    repo.set_head(&branch_ref).expect("set HEAD to topic branch");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout topic branch");
}

// ---------------------------------------------------------------------------
// Test 1: topic_has_roadmap presence/absence detection
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(not(unix), ignore)]
fn topic_has_roadmap_detects_presence_and_absence() {
    let script = skip_unless_dirtree_rdm!();
    let dir = tempdir().unwrap();
    let root = dir.path();

    // No roadmap dir → false.
    assert!(!topic_has_roadmap(TOPIC, root));

    // After `dirtree-rdm init`, the README.md is present → true.
    let _repo = common::init_repo_with_main_commit(root);
    dirtree_init_topic_roadmap(&script, root);
    assert!(topic_has_roadmap(TOPIC, root));
}

// ---------------------------------------------------------------------------
// Test 2: ProposedResolution → done
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(not(unix), ignore)]
fn finish_cycle_proposed_resolution_marks_leaf_done() {
    let script = skip_unless_dirtree_rdm!();
    let dir = tempdir().unwrap();
    let root = dir.path();

    let _repo = common::init_repo_with_main_commit(root);
    run_init(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod init");
    // `run_init` now scaffolds `needs-pi-review`; drive the real PI-ack
    // edge (`needs-pi-review` → `pi-reviewed`) so the subsequent
    // `begin-cycle` consumes it to `active`, matching this test's intent
    // of exercising `finish-cycle` from an active cycle.
    run_ack(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod ack");
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-a");

    checkout_topic_branch(root);
    // Honesty-contract L3 gate: commit the roadmap leaf + ancestor
    // READMEs `dirtree-rdm add` created ONTO topic/<TOPIC> (the
    // cycle's branch). Production agents do this explicitly;
    // finish-cycle's close commit will pick up any post-gate
    // mutations dirtree-rdm makes during the update step.
    common::commit_workdir(root, "test: commit roadmap leaf before cycle");
    run_begin_cycle(root, TOPIC, false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    let args = finish_args(
        root,
        CycleOutcome::ProposedResolution,
        vec![leaf_ref.clone()],
        None,
    );
    run_finish_cycle(&args, root).expect("finish-cycle");

    let status = dirtree_status_of(&script, root, &leaf_ref);
    assert_eq!(status, "done", "expected leaf marked `done`, got `{status}`");
}

// ---------------------------------------------------------------------------
// Test 3: Open → no roadmap update
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(not(unix), ignore)]
fn finish_cycle_open_outcome_leaves_roadmap_unchanged() {
    let script = skip_unless_dirtree_rdm!();
    let dir = tempdir().unwrap();
    let root = dir.path();

    let _repo = common::init_repo_with_main_commit(root);
    run_init(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod init");
    // `run_init` now scaffolds `needs-pi-review`; drive the real PI-ack
    // edge (`needs-pi-review` → `pi-reviewed`) so the subsequent
    // `begin-cycle` consumes it to `active`, matching this test's intent
    // of exercising `finish-cycle` from an active cycle.
    run_ack(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod ack");
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-b");

    let before = dirtree_status_of(&script, root, &leaf_ref);

    checkout_topic_branch(root);
    common::commit_workdir(root, "test: commit roadmap leaf before cycle");
    run_begin_cycle(root, TOPIC, false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    let args = finish_args(root, CycleOutcome::Open, vec![leaf_ref.clone()], None);
    run_finish_cycle(&args, root).expect("finish-cycle");

    let after = dirtree_status_of(&script, root, &leaf_ref);
    assert_eq!(
        before, after,
        "Open outcome must leave roadmap status unchanged (before=`{before}`, after=`{after}`)"
    );
}

// ---------------------------------------------------------------------------
// Test 4: BlockedOnQuestions → blocked
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(not(unix), ignore)]
fn finish_cycle_blocked_on_questions_marks_leaf_blocked() {
    let script = skip_unless_dirtree_rdm!();
    let dir = tempdir().unwrap();
    let root = dir.path();

    let _repo = common::init_repo_with_main_commit(root);
    run_init(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod init");
    // `run_init` now scaffolds `needs-pi-review`; drive the real PI-ack
    // edge (`needs-pi-review` → `pi-reviewed`) so the subsequent
    // `begin-cycle` consumes it to `active`, matching this test's intent
    // of exercising `finish-cycle` from an active cycle.
    run_ack(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod ack");
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-c");

    checkout_topic_branch(root);
    common::commit_workdir(root, "test: commit roadmap leaf before cycle");
    run_begin_cycle(root, TOPIC, false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    let args = finish_args(
        root,
        CycleOutcome::BlockedOnQuestions,
        vec![leaf_ref.clone()],
        None,
    );
    run_finish_cycle(&args, root).expect("finish-cycle");

    let status = dirtree_status_of(&script, root, &leaf_ref);
    assert_eq!(
        status, "blocked",
        "expected leaf marked `blocked`, got `{status}`"
    );
}
