//! End-to-end happy path for the standardized `umbod next → begin-cycle →
//! finish-cycle` operational path (the retired `umbod wake` used to sit
//! between "PI reviewed" and "cycle started"; this pins that the three
//! surviving commands compose correctly in a real temp git repo).
//!
//! Flow exercised:
//! 1. A topic sits `pi-reviewed` (as if the PI had just run `umbod ack`).
//! 2. `umbod next` selects it — the shared [`crate::selection`] predicate
//!    ranks it as the sole eligible candidate.
//! 3. `umbod begin-cycle` consumes `pi-reviewed → active`, checks out
//!    `topic/<slug>`, allocates `cycles/cycle-000/`, and snapshots the PI
//!    files.
//! 4. `umbod finish-cycle` closes the cycle (`Open` outcome, per-cycle
//!    cadence → flips back to `needs-pi-review`), tags it, and merges the
//!    topic branch back into `main`.

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::pi::next::run_next_to;
use umbod::cycles::cycle_dir_path;
use umbod::git_ops::cycle_tag_name;
use umbod::state::{parse_status, TopicState};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

// --- fixtures (mirrors tests/cmd_finish_cycle.rs) ---------------------------

fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("git init");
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

fn write_test_gitignore(main_root: &Path) {
    fs::write(main_root.join(".gitignore"), ".umbod/\n").unwrap();
}

fn commit_workdir(main_root: &Path, summary: &str) {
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
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .expect("commit");
}

/// Scaffold a `pi-reviewed` topic on `main` — i.e. a topic the PI has
/// already acked, ready to be picked up by `umbod next` and started via
/// `umbod begin-cycle`.
fn scaffold_pi_reviewed_topic_on_main(main_root: &Path, slug: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: pi-reviewed\n\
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
    write_test_gitignore(main_root);
    commit_workdir(main_root, "test: scaffold pi-reviewed topic for flow fixture");
}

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

fn run_next_json(root: &Path) -> Value {
    let mut buf: Vec<u8> = Vec::new();
    run_next_to(root, false, OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("umbod next must succeed");
    serde_json::from_slice(&buf).expect("umbod next --json must parse")
}

// --- happy path --------------------------------------------------------------

#[test]
fn cmd_next_begin_flow_happy_path() {
    let dir = tempdir().unwrap();
    let project_root = dir.path();
    let repo = init_repo_with_main_commit(project_root);
    scaffold_pi_reviewed_topic_on_main(project_root, TOPIC);

    // Step 1: `umbod next` selects the sole pi-reviewed, eligible topic.
    let next_out = run_next_json(project_root);
    assert_eq!(
        next_out["winner"], TOPIC,
        "umbod next must select the pi-reviewed topic, got: {next_out}",
    );

    // Step 2: `umbod begin-cycle` consumes pi-reviewed -> active.
    checkout_topic_branch(&repo, TOPIC);
    run_begin_cycle(
        project_root,
        TOPIC,
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed");

    let topic_root = project_root.join("__threads__").join(TOPIC);
    let (fm_after_begin, _) = parse_status(&topic_root.join("STATUS.md")).unwrap();
    assert_eq!(
        fm_after_begin.state,
        TopicState::Active,
        "begin-cycle must consume pi-reviewed -> active",
    );
    let cycle_dir = project_root
        .join("__threads__")
        .join(TOPIC)
        .join("cycles")
        .join("cycle-000");
    assert!(cycle_dir.is_dir(), "begin-cycle must allocate cycle-000/");

    // A now-selected/started topic must no longer be the `next` winner
    // (its state is `active`, still selection-eligible, but there is
    // nothing else to distinguish — the point here is simply that the
    // FSM transition landed; re-querying `next` still returns it since
    // it remains the only eligible topic).
    let next_after_begin = run_next_json(project_root);
    assert_eq!(next_after_begin["winner"], TOPIC);

    // Step 3: `umbod finish-cycle` closes the cycle. `begin-cycle`
    // already planted a writable in-place WORKLOG.md template in the
    // cycle dir; `finish-cycle` now refuses unless it has been authored
    // (the unauthored-WORKLOG gate), so append a non-template line
    // before closing the cycle.
    let topic_for_worklog = enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == TOPIC)
        .unwrap();
    let worklog_path = cycle_dir_path(&topic_for_worklog, 0).join("WORKLOG.md");
    let mut worklog_content = fs::read_to_string(&worklog_path).unwrap_or_default();
    worklog_content.push_str("\nAuthored by the test fixture for this cycle.\n");
    fs::write(&worklog_path, worklog_content).unwrap();

    let args = FinishCycleArgs {
        topic: TOPIC.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    let finish_out =
        run_finish_cycle(&args, project_root).expect("finish-cycle must succeed");
    assert_eq!(finish_out.cycle, 0);
    assert_eq!(
        finish_out.state,
        TopicState::NeedsPiReview,
        "per-cycle cadence + Open outcome must flip to needs-pi-review",
    );
    assert!(finish_out.tagged);

    let (fm_after_finish, _) = parse_status(&topic_root.join("STATUS.md")).unwrap();
    assert_eq!(fm_after_finish.state, TopicState::NeedsPiReview);

    // Cycle dir contains the three immutable handoff files.
    let topic = enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == TOPIC)
        .unwrap();
    let cycle_dir_path = cycle_dir_path(&topic, 0);
    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        assert!(
            cycle_dir_path.join(name).is_file(),
            "expected `{name}` under {}",
            cycle_dir_path.display()
        );
    }

    // The cycle tag exists and the topic branch was merged back to main.
    let tag = cycle_tag_name(TOPIC, 0);
    let tag_ref = format!("refs/tags/{tag}");
    assert!(repo.find_reference(&tag_ref).is_ok(), "cycle tag must exist");

    // The freshly-closed topic is `needs-pi-review` again, so `umbod
    // next` must no longer select it (it needs another `umbod ack`).
    let next_after_finish = run_next_json(project_root);
    assert!(
        next_after_finish["winner"].is_null(),
        "a needs-pi-review topic must not be selected after finish-cycle, got: {next_after_finish}",
    );
}
