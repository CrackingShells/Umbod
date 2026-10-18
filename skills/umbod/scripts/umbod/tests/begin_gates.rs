//! `begin-cycle` opens a fresh cycle only from an eligible topic (v0.11.0
//! `begin_cycle_gates` leaf).
//!
//! Evidence: round-07 scenario S6c. `begin-cycle` used to start a cycle
//! for a topic in `needs-pi-review`, `paused`, `stalled`, `closed` or
//! legacy `blocked`, and for a topic with an open hard question, although
//! `umbod next` would never have selected it. The gate refuses those
//! BEFORE any cycle directory, WORKLOG, snapshot ref or STATUS write.
//! `--resume` of an Open cycle is deliberately outside the gate: a
//! crashed finish can leave an uncommitted `needs-pi-review` STATUS and
//! an in-cycle `ask --hard` must not strand the cycle.
//!
//! The suite drives the library handlers in-process and reuses
//! `tests/common`; the scaffold helpers are file-local per convention.

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::{tempdir, TempDir};
use umbod::cli::OutputMode;
use umbod::commands::llm::ask::{run_ask, AskRequest};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::cycles::{cycle_dir_path, latest_cycle};
use umbod::questions::QuestionPriority;
use umbod::state::TopicState;
use umbod::topics::{enumerate_topics, Topic};
use umbod::ux::color::ColorConfig;

const SLUG: &str = "alpha";

// --- fixtures ---------------------------------------------------------------

/// Scaffold `__threads__/<slug>/` on main in `state` with `questions` as
/// QUESTIONS.md, and commit it.
///
/// NOT moved to `tests/common`: the `scaffold_*` family has 3+
/// incompatible signatures across the suite (state and QUESTIONS body
/// are parameters here).
fn scaffold_topic_in_main(main_root: &Path, slug: &str, state: &str, questions: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: {state}\n\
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
    fs::write(topic_dir.join("QUESTIONS.md"), questions).unwrap();
    common::write_gitignore(main_root, &[]);
    common::commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Create `topic/<slug>` from HEAD and switch HEAD onto it.
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    repo.set_head(&format!("refs/heads/{branch_name}")).unwrap();
}

fn project(state: &str, questions: &str) -> (TempDir, Repository) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), SLUG, state, questions);
    checkout_topic_branch(&repo, SLUG);
    (dir, repo)
}

fn topic_of(dir: &Path) -> Topic {
    enumerate_topics(dir)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == SLUG)
        .expect("topic enumerable")
}

fn status_bytes(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("__threads__").join(SLUG).join("STATUS.md")).unwrap()
}

fn begin(dir: &Path, resume: bool, abort_prior: bool) -> anyhow::Result<()> {
    run_begin_cycle(dir, SLUG, resume, abort_prior, OutputMode::Human, &ColorConfig::disabled())
}

fn snapshot_refs(repo: &Repository) -> Vec<String> {
    repo.references_glob("refs/umbod/snapshots/*/*")
        .unwrap()
        .map(|r| r.unwrap().name().unwrap().to_owned())
        .collect()
}

fn cycle_entries(dir: &Path) -> Vec<String> {
    let cycles = dir.join("__threads__").join(SLUG).join("cycles");
    match fs::read_dir(&cycles) {
        Ok(rd) => rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Assert `msg` states facts only: no command, no flag, no remedy verb.
fn assert_fact_only(msg: &str) {
    for banned in ["umbod ", "run `", "--", "pass ", "recover", "repair"] {
        assert!(!msg.contains(banned), "message must not contain `{banned}`; got: {msg}");
    }
}

/// The shared body of the per-state tests: `begin-cycle` on a topic in
/// `state` is `E_REFUSED`, names the topic and the state, and leaves no
/// cycle dir, no snapshot ref and the STATUS bytes unchanged.
fn assert_state_refused(state: &str, resume: bool) {
    let (dir, repo) = project(state, "# Questions\n");
    let before = status_bytes(dir.path());
    assert!(snapshot_refs(&repo).is_empty(), "fixture must start without snapshot refs");

    let err = begin(dir.path(), resume, false).unwrap_err();
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains(SLUG), "refusal must name the topic; got: {msg}");
    assert!(msg.contains(state), "refusal must name the state `{state}`; got: {msg}");
    assert!(
        msg.contains("active or pi-reviewed"),
        "refusal must state the eligible states; got: {msg}"
    );
    assert_fact_only(&msg);

    assert!(cycle_entries(dir.path()).is_empty(), "no cycle dir may be created");
    assert_eq!(latest_cycle(&topic_of(dir.path())).unwrap(), None);
    assert!(snapshot_refs(&repo).is_empty(), "no snapshot ref may be written");
    assert_eq!(status_bytes(dir.path()), before, "STATUS.md must be byte-identical");
}

// --- 1. non-eligible states are refused --------------------------------------

#[test]
fn begin_refuses_needs_pi_review() {
    assert_state_refused("needs-pi-review", false);
}

#[test]
fn begin_refuses_paused() {
    assert_state_refused("paused", false);
}

#[test]
fn begin_refuses_stalled() {
    assert_state_refused("stalled", false);
}

#[test]
fn begin_refuses_closed() {
    assert_state_refused("closed", false);
}

#[test]
fn begin_refuses_legacy_blocked() {
    assert_state_refused("blocked", false);
}

/// `--resume` with no Open cycle behaves as a fresh begin, so the gate
/// applies to it too: there is nothing to resume.
#[test]
fn begin_resume_without_open_cycle_is_gated() {
    assert_state_refused("paused", true);
}

// --- 2. hard questions -------------------------------------------------------

const MIXED_QUESTIONS: &str = "# Questions\n\n\
## Q-001 Which dtype budget?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\n\n\
## Q-002 Already settled?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\nyes\n\n\
## Q-003 Nice-to-have wording?\n*asked: cycle-001*\n*priority: soft*\n*answer:*\n\n\
## Q-004 Which cluster?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\n\n";

#[test]
fn begin_refuses_open_hard_question() {
    for state in ["active", "pi-reviewed"] {
        let (dir, repo) = project(state, MIXED_QUESTIONS);
        let before = status_bytes(dir.path());

        let err = begin(dir.path(), false, false).unwrap_err();
        common::expect_refused(&err);
        let msg = err.to_string();
        assert!(msg.contains(SLUG), "[{state}] refusal must name the topic; got: {msg}");
        assert!(
            msg.contains("open hard question(s): Q-001, Q-004"),
            "[{state}] refusal must name exactly the open hard ids; got: {msg}"
        );
        assert!(!msg.contains("Q-002"), "[{state}] an answered question is not named; got: {msg}");
        assert!(!msg.contains("Q-003"), "[{state}] a soft question is not named; got: {msg}");
        assert_fact_only(&msg);

        assert!(cycle_entries(dir.path()).is_empty(), "[{state}] no cycle dir may be created");
        assert!(snapshot_refs(&repo).is_empty(), "[{state}] no snapshot ref may be written");
        assert_eq!(status_bytes(dir.path()), before, "[{state}] STATUS.md must be unchanged");
    }
}

#[test]
fn begin_allows_open_soft_question() {
    let (dir, repo) = project(
        "active",
        "# Questions\n\n## Q-001 Nice-to-have wording?\n*asked: cycle-001*\n*priority: soft*\n*answer:*\n\n",
    );
    begin(dir.path(), false, false).expect("an open soft question must not refuse a begin");
    assert!(cycle_dir_path(&topic_of(dir.path()), 0).is_dir());
    assert_eq!(snapshot_refs(&repo).len(), 1, "snapshot ref must be written");
}

// --- 3. --resume of an Open cycle bypasses the gate ---------------------------

#[test]
fn begin_resume_bypasses_gate_with_hard_question() {
    let (dir, _repo) = project("active", "# Questions\n");
    begin(dir.path(), false, false).expect("begin-cycle 0");

    // An in-cycle `ask --hard`: the cycle must stay resumable.
    run_ask(
        AskRequest {
            topic: Some(SLUG),
            id: None,
            text: Some("blocking?"),
            revise: false,
            withdraw: false,
            priority: Some(QuestionPriority::Hard),
        },
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("ask --hard");
    assert_eq!(
        umbod::state::count_open_hard_questions(&topic_of(dir.path()).root).unwrap(),
        1,
        "fixture must carry an open hard question"
    );

    begin(dir.path(), true, false).expect("--resume must bypass the hard-question gate");
    let topic = topic_of(dir.path());
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0), "no second cycle may be opened");
    assert_eq!(cycle_entries(dir.path()), vec!["cycle-000".to_owned()]);
}

#[test]
fn begin_resume_bypasses_gate_with_uncommitted_needs_pi_review() {
    let (dir, _repo) = project("active", "# Questions\n");
    begin(dir.path(), false, false).expect("begin-cycle 0");

    // A crashed finish-cycle: STATUS already flipped, nothing committed.
    common::force_state(dir.path(), SLUG, TopicState::NeedsPiReview);
    let before = status_bytes(dir.path());

    begin(dir.path(), true, false).expect("--resume must bypass the state gate");
    let topic = topic_of(dir.path());
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0), "no second cycle may be opened");
    assert_eq!(cycle_entries(dir.path()), vec!["cycle-000".to_owned()]);
    assert_eq!(status_bytes(dir.path()), before, "a resume must not rewrite STATUS.md");
}

// --- 4. --abort-prior refuses before discarding ------------------------------

/// `--abort-prior` is a fresh begin after a discard. When the gate would
/// refuse, the Open cycle must survive: the refusal comes before the
/// discard, not after it.
#[test]
fn begin_abort_prior_refusal_keeps_open_cycle() {
    let (dir, repo) = project("active", "# Questions\n");
    begin(dir.path(), false, false).expect("begin-cycle 0");
    let scratch = cycle_dir_path(&topic_of(dir.path()), 0).join("scratch.md");
    fs::write(&scratch, "work in progress\n").unwrap();

    common::force_state(dir.path(), SLUG, TopicState::Paused);
    let before = status_bytes(dir.path());
    let refs_before = snapshot_refs(&repo);

    let err = begin(dir.path(), false, true).unwrap_err();
    common::expect_refused(&err);
    assert!(err.to_string().contains("paused"), "got: {err}");

    assert_eq!(fs::read_to_string(&scratch).unwrap(), "work in progress\n", "open cycle must survive");
    assert_eq!(snapshot_refs(&repo), refs_before);
    assert_eq!(status_bytes(dir.path()), before);
}

// --- 5. an eligible pi-reviewed topic is still consumed ----------------------

#[test]
fn begin_consumes_pi_reviewed_after_the_gate() {
    let (dir, _repo) = project("pi-reviewed", "# Questions\n");
    begin(dir.path(), false, false).expect("pi-reviewed topic must begin");
    let (fm, _) = umbod::state::parse_status(
        &dir.path().join("__threads__").join(SLUG).join("STATUS.md"),
    )
    .unwrap();
    assert_eq!(fm.state, TopicState::Active, "pi-reviewed must be consumed to active");
}
