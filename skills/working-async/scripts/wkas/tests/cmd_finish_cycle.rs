//! Integration tests for `wkas finish-cycle` (Step 3 of cmd-llm-cycle).
//!
//! Each test plants a synthetic project under `tempdir()` with a topic
//! scaffold, calls [`run_begin_cycle`] to set up the cycle dir + PI
//! snapshot ref, and then exercises [`run_finish_cycle`] directly.
//! No binary spawning so we can assert on the structured output and
//! on-disk state.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use wkas::cli::CycleOutcome;
use wkas::commands::llm::begin_cycle::run_begin_cycle;
use wkas::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use wkas::cycles::cycle_dir_path;
use wkas::git_ops::cycle_tag_name;
use wkas::state::{parse_status, read_stall_counter, ReviewCadence, TopicState};
use wkas::topics::enumerate_topics;

// --- fixtures ---------------------------------------------------------------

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

fn scaffold_topic_in_main(main_root: &Path, slug: &str, cadence: &str, threshold: u32) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: {cadence}\n\
         stall_threshold: {threshold}\n\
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
    // gitignore the test worklog so the fixture is clean by the time
    // run_finish_cycle walks the working tree.
    write_test_gitignore(main_root);
    commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Write the test fixture's `.gitignore`. Entries cover ephemeral
/// scratch files the tests create at the project root (worklogs, draft
/// markdown) so the finish-cycle L3 gate treats them as exempt.
fn write_test_gitignore(main_root: &Path) {
    // Mirrors the wkas-managed gitignore block planted by `wkas init`
    // in production (`.wkas/` for runtime state under topic dirs) and
    // adds the scratch files this test suite creates at the project
    // root (worklog, draft markdown).
    let body = "\
        .wkas/\n\
        worklog.md\n\
        worklog*.md\n\
        wl.md\n\
        draft.md\n\
    ";
    fs::write(main_root.join(".gitignore"), body).unwrap();
}

/// Stage every untracked + modified file under `repo` and commit them
/// on the current HEAD. Used by the test fixtures to mirror what
/// `wkas init` would do in production (commit the topic scaffold) so
/// the honesty-contract L3 gate does not refuse on finish-cycle.
fn commit_workdir(main_root: &Path, summary: &str) {
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .expect("add_all");
    idx.write().expect("write index");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .expect("commit");
}

fn write_worklog(dir: &Path) -> std::path::PathBuf {
    let p = dir.join("worklog.md");
    fs::write(&p, "# Worklog\n\nWork items here.\n").unwrap();
    p
}

/// Create branch `topic/<slug>` from current HEAD and switch HEAD onto
/// it. `run_begin_cycle` refuses unless HEAD is on this branch — every
/// test that drives the LLM cycle pipeline must call this before
/// `run_begin_cycle`.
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

fn finish_args(
    slug: &str,
    outcome: CycleOutcome,
    worklog: &Path,
    escalation_reason: Option<&str>,
    no_tag: bool,
) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec!["__reports__/foo.md".to_owned()],
        roadmap_refs: vec![],
        worklog_file: worklog.to_owned(),
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag,
    }
}

// --- happy path: per-cycle cadence + Open outcome → NeedsPiReview -----------

#[test]
fn cmd_finish_cycle_per_cycle_open_flips_needs_pi_review() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    assert_eq!(out.cycle, 0);
    assert_eq!(out.state, TopicState::NeedsPiReview);
    assert!(out.tagged);

    // STATUS frontmatter on disk reflects the flip.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert_eq!(fm.state, TopicState::NeedsPiReview);
    assert_eq!(fm.review_cadence, ReviewCadence::PerCycle);

    // Cycle dir contains the three immutable files.
    let cycle_dir = cycle_dir_path(&topic, 0);
    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        assert!(
            cycle_dir.join(name).is_file(),
            "expected `{name}` under {}",
            cycle_dir.display()
        );
    }
}

// --- proposed-resolution outcome: state + flag flipped ----------------------

#[test]
fn cmd_finish_cycle_proposed_resolution_sets_flag() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args(
        "alpha",
        CycleOutcome::ProposedResolution,
        &worklog,
        None,
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert!(fm.proposed_resolution);
    assert_eq!(fm.state, TopicState::NeedsPiReview);
}

// --- blocked-on-questions outcome -------------------------------------------

#[test]
fn cmd_finish_cycle_blocked_on_questions_flips_to_review() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args(
        "alpha",
        CycleOutcome::BlockedOnQuestions,
        &worklog,
        None,
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);
}

// --- escalated outcome: requires escalation_reason --------------------------

#[test]
fn cmd_finish_cycle_escalated_requires_escalation_reason() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Escalated, &worklog, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    assert!(
        err.to_string().contains("escalation"),
        "expected escalation diagnostic, got: {err}"
    );
}

#[test]
fn cmd_finish_cycle_escalated_records_reason_in_status() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args(
        "alpha",
        CycleOutcome::Escalated,
        &worklog,
        Some("promote-to-Code irreversible action"),
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let (fm, _) = parse_status(&topic.status_path).unwrap();
    assert_eq!(
        fm.escalation_reason.as_deref(),
        Some("promote-to-Code irreversible action")
    );
}

// --- on-milestones cadence --------------------------------------------------

#[test]
fn cmd_finish_cycle_on_milestones_open_keeps_active() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(
        out.state,
        TopicState::Active,
        "on-milestones + Open must leave the topic Active"
    );
}

#[test]
fn cmd_finish_cycle_on_milestones_escalated_flips_to_review() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args(
        "alpha",
        CycleOutcome::Escalated,
        &worklog,
        Some("milestone hit"),
        false,
    );
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.state, TopicState::NeedsPiReview);
}

// --- stall counter ----------------------------------------------------------

#[test]
fn cmd_finish_cycle_stall_counter_increments_on_open_no_signal() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert_eq!(out.stall_counter, 1);

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let on_disk = read_stall_counter(&topic.root).unwrap();
    assert_eq!(on_disk, 1);
}

#[test]
fn cmd_finish_cycle_stall_counter_resets_on_resolution_signal() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");

    // Cycle 0: Open + no signal → counter=1.
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle 0");
    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out0 = run_finish_cycle(&args, dir.path()).expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);

    // Cycle 1: simulate `wkas ack` (touch .wkas/ack). begin-cycle then
    // capture-snapshot → finish-cycle should classify as resolution-shaped
    // and reset the counter to 0.
    let topic_root = dir.path().join("__threads__").join("alpha");
    let wkas_dir = topic_root.join(".wkas");
    fs::create_dir_all(&wkas_dir).unwrap();
    fs::write(wkas_dir.join("ack"), "").unwrap();

    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle 1");
    let args1 = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out1 = run_finish_cycle(&args1, dir.path()).expect("finish-cycle 1");
    assert_eq!(
        out1.stall_counter, 0,
        "resolution-shaped signal must reset the counter"
    );
}

#[test]
fn cmd_finish_cycle_counter_threshold_flips_to_stalled() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 2);
    checkout_topic_branch(&repo, "alpha");

    let worklog = write_worklog(dir.path());

    // Cycle 0: Open → counter=1, threshold=2 not yet reached, state stays Active.
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle 0");
    let args0 = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out0 = run_finish_cycle(&args0, dir.path()).expect("finish-cycle 0");
    assert_eq!(out0.stall_counter, 1);
    assert!(!out0.stalled);
    assert_eq!(out0.state, TopicState::Active);

    // Cycle 1: Open → counter=2 ≥ threshold=2, flip to Stalled.
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle 1");
    let args1 = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out1 = run_finish_cycle(&args1, dir.path()).expect("finish-cycle 1");
    assert_eq!(out1.stall_counter, 2);
    assert!(out1.stalled);
    assert_eq!(out1.state, TopicState::Stalled);
}

// --- --no-tag suppresses the cycle tag --------------------------------------

#[test]
fn cmd_finish_cycle_no_tag_skips_cycle_tag() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, true);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert!(!out.tagged);

    // Tag must not exist.
    let tag = cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag}");
    assert!(
        repo.find_reference(&tag_ref).is_err(),
        "no cycle tag must exist when --no-tag is set"
    );
}

// --- --artifacts staging in close commit ------------------------------------

#[test]
fn cmd_finish_cycle_commits_listed_artifacts() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // Write a real report under __reports__/<topic>/ so the artifact
    // path resolves and exists on disk.
    let reports_dir = dir.path().join("__reports__").join("alpha");
    fs::create_dir_all(&reports_dir).unwrap();
    let report_rel = "__reports__/alpha/cycle-000-result.md";
    let report_abs = dir.path().join(report_rel);
    let report_body = "# Cycle 0 result\n\nbody\n";
    fs::write(&report_abs, report_body).unwrap();

    let worklog = write_worklog(dir.path());
    let mut args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    args.artifacts = vec![report_rel.to_owned()];
    let _out = run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    // The HEAD commit must be the close-cycle commit; assert the
    // report blob is reachable through its tree.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head_commit.tree().unwrap();
    let entry = tree
        .get_path(Path::new(report_rel))
        .expect("artifact must be in close commit tree");
    let blob = entry.to_object(&repo).unwrap().peel_to_blob().unwrap();
    let blob_text = std::str::from_utf8(blob.content()).unwrap();
    assert_eq!(blob_text, report_body, "artifact blob content must match");
}

#[test]
fn cmd_finish_cycle_ignores_artifacts_outside_reports_dir() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // Write a draft at the project root — outside __reports__/alpha/.
    let draft_rel = "draft.md";
    fs::write(dir.path().join(draft_rel), "draft body\n").unwrap();

    let worklog = write_worklog(dir.path());
    let mut args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    args.artifacts = vec![draft_rel.to_owned()];
    let _out = run_finish_cycle(&args, dir.path())
        .expect("finish-cycle must succeed even with foreign artifact");

    // The close commit's tree must NOT contain `draft.md`.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head_commit.tree().unwrap();
    let entry = tree.get_path(Path::new(draft_rel));
    assert!(
        entry.is_err(),
        "foreign artifact must NOT be staged in close commit"
    );
}

// --- replay-from-git: checkout the cycle tag → cycle dir reproduced ---------

#[test]
fn cmd_finish_cycle_replay_from_git_via_tag() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle");
    assert!(out.tagged);

    // Resolve the tag → tree → check three cycle files exist.
    let tag_name = cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag_name}");
    let r = repo.find_reference(&tag_ref).expect("tag must exist");
    let commit = r.peel_to_commit().expect("commit");
    let tree = commit.tree().expect("tree");
    let topic_subtree = tree
        .get_path(Path::new("__threads__/alpha/cycles/cycle-000"))
        .expect("cycle dir tree entry must exist")
        .to_object(&repo)
        .unwrap()
        .into_tree()
        .expect("cycle dir entry must be a tree");
    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        assert!(
            topic_subtree.get_name(name).is_some(),
            "missing `{name}` in tagged tree"
        );
    }
}

// --- L3 honesty-contract gate ---------------------------------------------
//
// `wkas finish-cycle` refuses on a working tree with uncommitted,
// non-gitignored files outside the artifact exemption set
// (`__reports__/<slug>/`, `__roadmap__/<slug>/`). The gate fires before
// any other side effect, so a tree that violates it never reaches the
// snapshot-drift check or the cycle-file writes.

#[test]
fn finish_cycle_refuses_with_uncommitted_non_artifact_files() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // Untraced file outside the exemption set: the L3 gate must catch
    // this. `data/` does not match either `__reports__/<slug>/` or
    // `__roadmap__/<slug>/`, and it is not gitignored, so the gate
    // refuses the cycle.
    let data_dir = dir.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    fs::write(data_dir.join("foo.txt"), "scratch data the agent forgot to commit").unwrap();

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    let err = run_finish_cycle(&args, dir.path()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("non-artifact"),
        "expected L3-gate refusal diagnostic, got: {msg}"
    );
    assert!(
        msg.contains("data/foo.txt"),
        "expected offending path in diagnostic, got: {msg}"
    );
}

#[test]
fn finish_cycle_allows_uncommitted_under_reports_prefix() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // Untraced report under `__reports__/<slug>/`: the close commit
    // auto-stages files passed via `--artifacts`, so leaving them
    // uncommitted at gate-time is *expected* — the gate must exempt
    // this prefix.
    let reports_dir = dir.path().join("__reports__").join("alpha");
    fs::create_dir_all(&reports_dir).unwrap();
    fs::write(reports_dir.join("03-result.md"), "# cycle report\n").unwrap();

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    run_finish_cycle(&args, dir.path()).expect("L3 gate must exempt __reports__/<slug>/");
}

#[test]
fn finish_cycle_allows_uncommitted_under_roadmap_prefix() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // Untraced roadmap leaf under `__roadmap__/<slug>/`: the
    // roadmap-update step (when present) auto-stages these, so the
    // gate exempts the prefix forward-compat with Notice 01's
    // accepted-but-not-yet-implemented work.
    let roadmap_dir = dir.path().join("__roadmap__").join("alpha");
    fs::create_dir_all(&roadmap_dir).unwrap();
    fs::write(roadmap_dir.join("leaf.md"), "# leaf task\n").unwrap();

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    run_finish_cycle(&args, dir.path()).expect("L3 gate must exempt __roadmap__/<slug>/");
}

#[test]
fn finish_cycle_allows_gitignored_files() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, false).expect("begin-cycle");

    // `wl.md` is in the test fixture's `.gitignore` (see
    // `write_test_gitignore`). git status with `include_ignored(false)`
    // does not surface it, so the L3 gate must not refuse.
    fs::write(dir.path().join("wl.md"), "untracked but gitignored scratch\n").unwrap();

    let worklog = write_worklog(dir.path());
    let args = finish_args("alpha", CycleOutcome::Open, &worklog, None, false);
    run_finish_cycle(&args, dir.path()).expect("L3 gate must exempt gitignored files");
}
