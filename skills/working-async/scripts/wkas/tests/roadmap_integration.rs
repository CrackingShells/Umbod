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

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use wkas::cli::CycleOutcome;
use wkas::commands::llm::begin_cycle::run_begin_cycle;
use wkas::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use wkas::commands::pi::init::run_init;
use wkas::integration::roadmap::topic_has_roadmap;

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

/// Initialise a repo with a `main` branch + one commit so `wkas init`
/// has a `HEAD` to branch from. Mirrors the helper used by `cmd_init`
/// and `precommit_e2e`.
fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("git init");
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
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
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

/// Build a [`FinishCycleArgs`] for the test topic. `worklog_file` is
/// written under `dir` so a fresh tempdir is enough for each test.
fn finish_args(
    dir: &Path,
    outcome: CycleOutcome,
    roadmap_refs: Vec<String>,
    escalation_reason: Option<&str>,
) -> FinishCycleArgs {
    let worklog = dir.join("worklog.md");
    fs::write(&worklog, "# Worklog\nWork.\n").unwrap();
    FinishCycleArgs {
        topic: TOPIC.to_owned(),
        outcome,
        next_decision: "next".to_owned(),
        artifacts: vec![],
        roadmap_refs,
        worklog_file: worklog,
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag: false,
    }
}

/// `wkas init` puts STATUS/INTENT/etc. inside the topic worktree; the
/// finish-cycle handler reads them from the main project root via
/// `enumerate_topics`. Replicate the worktree's `__threads__/<TOPIC>/`
/// into the project root so the main checkout sees the same files —
/// matches the pattern the cmd-llm-cycle leaf uses for end-to-end tests.
fn copy_topic_to_main(project_root: &Path) {
    let main_topic = project_root.join("__threads__").join(TOPIC);
    fs::create_dir_all(&main_topic).unwrap();
    let worktree_topic = project_root
        .join(".wkas")
        .join("worktrees")
        .join(TOPIC)
        .join("__threads__")
        .join(TOPIC);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        let src = worktree_topic.join(name);
        let dst = main_topic.join(name);
        fs::copy(&src, &dst).unwrap_or_else(|e| {
            panic!(
                "failed to copy `{}` -> `{}`: {e}",
                src.display(),
                dst.display()
            )
        });
    }
    // Stage and commit the synthetic copy on `main` so begin-cycle's
    // snapshot capture finds the files in the index.
    let repo = Repository::open(project_root).unwrap();
    let mut idx = repo.index().unwrap();
    let rel = Path::new("__threads__").join(TOPIC);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        idx.add_path(&rel.join(name)).unwrap();
    }
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "test: stage topic on main",
        &tree,
        &[&parent],
    )
    .unwrap();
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
    let _repo = init_repo_with_main_commit(root);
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

    let _repo = init_repo_with_main_commit(root);
    run_init(TOPIC, root, false).expect("wkas init");
    copy_topic_to_main(root);
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-a");

    run_begin_cycle(root, TOPIC, false, false, false).expect("begin-cycle");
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

    let _repo = init_repo_with_main_commit(root);
    run_init(TOPIC, root, false).expect("wkas init");
    copy_topic_to_main(root);
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-b");

    let before = dirtree_status_of(&script, root, &leaf_ref);

    run_begin_cycle(root, TOPIC, false, false, false).expect("begin-cycle");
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

    let _repo = init_repo_with_main_commit(root);
    run_init(TOPIC, root, false).expect("wkas init");
    copy_topic_to_main(root);
    dirtree_init_topic_roadmap(&script, root);
    let leaf_ref = dirtree_add_leaf(&script, root, "leaf-c");

    run_begin_cycle(root, TOPIC, false, false, false).expect("begin-cycle");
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
