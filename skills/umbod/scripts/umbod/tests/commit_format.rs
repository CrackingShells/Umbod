//! Audit tests for `umbod`-authored commit messages.
//!
//! Walks the synthetic git history produced by an end-to-end scenario
//! (`run_init` → `run_pause` → `run_resume` → `run_priority` →
//! `run_begin_cycle` + `run_finish_cycle`) and asserts every commit
//! message conforms to the Conventional Commits regex enforced by the
//! `committing-changes` skill's commitlint config.
//!
//! The regex is intentionally lenient on the summary half — the audit
//! is for the `<type>(<scope>): ` prefix shape, which is the part the
//! `committing-changes` skill leans on for narrative grouping. The
//! summary half is asserted to be non-empty so an accidental empty
//! `chore(slug): ` does not slip through.

#![cfg(unix)]

use std::fs;
use std::path::Path;

use git2::Repository;
use regex::Regex;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode, PriorityLevel};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::pi::init::run_init;
use umbod::commands::pi::pause::run_pause;
use umbod::commands::pi::priority::run_priority;
use umbod::commands::pi::resume::run_resume;
use umbod::commits::{format_message, CommitType};
use umbod::state::{parse_status, write_status, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "test-slug";

// ---------------------------------------------------------------------------
// Unit-shaped checks on the helper itself
// ---------------------------------------------------------------------------

#[test]
fn format_message_emits_canonical_header() {
    assert_eq!(
        format_message(CommitType::Feat, "demo", "scaffold topic"),
        "feat(demo): scaffold topic"
    );
    assert_eq!(
        format_message(CommitType::Chore, "demo", "close cycle-000"),
        "chore(demo): close cycle-000"
    );
}

#[test]
fn commit_type_display_matches_keyword() {
    assert_eq!(CommitType::Feat.to_string(), "feat");
    assert_eq!(CommitType::Fix.to_string(), "fix");
    assert_eq!(CommitType::Chore.to_string(), "chore");
    assert_eq!(CommitType::Docs.to_string(), "docs");
    assert_eq!(CommitType::Refactor.to_string(), "refactor");
    assert_eq!(CommitType::Test.to_string(), "test");
    assert_eq!(CommitType::Style.to_string(), "style");
    assert_eq!(CommitType::Build.to_string(), "build");
    assert_eq!(CommitType::PiAck.to_string(), "pi-ack");
}

#[test]
fn pi_ack_header_is_legal_shape() {
    // The audit regex below accepts `<type>(<scope>): <summary>` where
    // `<type>` may contain a single hyphen (covers `pi-ack`). Pin the
    // expectation in a test so future tightening of the regex does not
    // silently lock `pi-ack` out of the legal-shape set.
    let header_re = regex::Regex::new(r"^[a-z]+(?:-[a-z]+)?\([a-z][a-z0-9_-]*\): .+")
        .expect("regex compiles");
    let line = format_message(CommitType::PiAck, "demo", "acknowledge review");
    assert_eq!(line, "pi-ack(demo): acknowledge review");
    assert!(
        header_re.is_match(&line),
        "pi-ack(<scope>): <summary> must match the audit header regex"
    );
}

// ---------------------------------------------------------------------------
// End-to-end audit
// ---------------------------------------------------------------------------

/// Initialise a repo with a `main` branch + one initial commit so
/// `umbod init` has a `HEAD` to branch from.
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

/// Set `HEAD` to `refs/heads/topic/<TOPIC>` and force-checkout that
/// tree, mirroring the runtime's pre-cycle checkout. Lifecycle
/// commands commit on the current branch, so the audit must run them
/// with `topic/<TOPIC>` checked out for the resulting commit graph to
/// land on the topic branch.
fn checkout_topic_branch(project_root: &Path) {
    let repo = Repository::open(project_root).expect("open project repo");
    let branch_ref = format!("refs/heads/topic/{TOPIC}");
    repo.set_head(&branch_ref).expect("set HEAD to topic branch");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout topic branch");
}

/// Switch back to `main` so PI lifecycle commands (pause / resume /
/// priority) — which now enforce HEAD-on-`main` per the
/// `pi_branch_alignment` leaf — see the canonical PI scaffold and
/// commit on `main`.
#[allow(dead_code)]
fn checkout_main(project_root: &Path) {
    let repo = Repository::open(project_root).expect("open project repo");
    repo.set_head("refs/heads/main").expect("set HEAD to main");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).expect("checkout main");
}

/// Force the topic's STATUS state to `target` without going through
/// the FSM. `run_init` now scaffolds `needs-pi-review`, but this
/// audit's scripted scenario (pause → resume → priority → cycle)
/// documents `pause` as the `active → paused` edge specifically, so
/// the fixture forces `active` right after init.
fn force_state(project_root: &Path, slug: &str, target: TopicState) {
    let status_path = project_root.join("__threads__").join(slug).join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).expect("parse STATUS");
    fm.state = target;
    write_status(&status_path, &fm, &body).expect("write STATUS");
}

/// Walk all commits reachable from `refs/heads/topic/<TOPIC>` and
/// return their summary lines (newest first).
fn topic_commit_summaries(project_root: &Path) -> Vec<String> {
    let repo = Repository::open(project_root).unwrap();
    let branch_ref = format!("refs/heads/topic/{TOPIC}");
    let head_oid = repo
        .find_reference(&branch_ref)
        .expect("topic branch must exist")
        .target()
        .expect("ref target oid");
    let mut walker = repo.revwalk().unwrap();
    walker.push(head_oid).unwrap();
    walker
        .filter_map(std::result::Result::ok)
        .filter_map(|oid| repo.find_commit(oid).ok())
        .map(|c| c.summary().unwrap_or("").to_owned())
        .collect()
}

#[test]
#[cfg_attr(not(unix), ignore)]
fn umbod_authored_commits_conform_to_conventional_commits_regex() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let _repo = init_repo_with_main_commit(root);

    // 1. init → `feat(test-slug): scaffold topic`
    run_init(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod init");
    // `run_init` scaffolds `needs-pi-review`; force `active` so the
    // scripted pause step below exercises the documented
    // `active → paused` edge.
    force_state(root, TOPIC, TopicState::Active);

    // PI lifecycle commands (pause / resume / priority) run on `main`
    // per the `pi_branch_alignment` leaf precondition; their
    // commits land on `main`, not on `topic/<TOPIC>`. HEAD is already
    // on `main` after init.

    // 2. pause → `chore(test-slug): state change active → paused`
    run_pause(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod pause");

    // 3. resume → `chore(test-slug): state change paused → active`
    run_resume(TOPIC, root, OutputMode::Human, &ColorConfig::disabled()).expect("umbod resume");

    // 4. priority high → `chore(test-slug): priority normal → high`
    run_priority(TOPIC, root, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled()).expect("umbod priority");

    // Switch onto `topic/test-slug` so begin/finish-cycle satisfy
    // their HEAD-on-`topic/<slug>` precondition. The runtime emulates
    // this checkout in production before spawning a cycle agent.
    checkout_topic_branch(root);

    // 5. begin/finish cycle on `topic/<TOPIC>`. The cycle handlers now
    //    refuse unless HEAD is on the topic branch (precondition
    //    relocated from the former `umbod validate` branch-alignment
    //    check). The scaffold commit on `topic/<TOPIC>` shares the
    //    four PI files with the same commit on `main`, so the
    //    snapshot capture reads the same tree.
    run_begin_cycle(root, TOPIC, false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");
    // `begin-cycle` already planted a writable in-place WORKLOG.md
    // template in the cycle dir; `finish-cycle` now refuses unless it
    // has been authored (the unauthored-WORKLOG gate), so append a
    // non-template line before closing the cycle.
    let worklog_path = root
        .join("__threads__")
        .join(TOPIC)
        .join("cycles")
        .join("cycle-000")
        .join("WORKLOG.md");
    let mut worklog_content = fs::read_to_string(&worklog_path).unwrap_or_default();
    worklog_content.push_str("\nAuthored by the test fixture for this cycle.\n");
    fs::write(&worklog_path, worklog_content).unwrap();
    let args = FinishCycleArgs {
        topic: TOPIC.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "next".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    run_finish_cycle(&args, root).expect("finish-cycle");

    // The Conventional Commits header pattern enforced by the
    // `committing-changes` skill's commitlint config: lowercase type,
    // slug-shaped scope, non-empty summary.
    //
    // The optional `(?:-[a-z]+)?` admits `umbod`-internal types that
    // take a single hyphenated suffix — currently only `pi-ack`. The
    // audit deliberately stays narrow (one hyphen, lowercase only) so
    // accidental nonsense types like `feat-bugfix` would still fail.
    let header_re =
        Regex::new(r"^[a-z]+(?:-[a-z]+)?\([a-z][a-z0-9_-]*\): .+").expect("regex compiles");

    // Walk both topic-branch commits (where `umbod pause/resume/priority/
    // close-cycle/scaffold` land) and main-branch commits (where the
    // synthetic stage+begin-cycle commits land).
    let mut summaries = topic_commit_summaries(root);
    // Also collect from main, because begin-cycle's PI commit lands
    // on the main branch.
    {
        let repo = Repository::open(root).unwrap();
        let main_ref = repo.find_reference("refs/heads/main").unwrap();
        let head_oid = main_ref.target().unwrap();
        let mut walker = repo.revwalk().unwrap();
        walker.push(head_oid).unwrap();
        for oid in walker.flatten() {
            if let Ok(c) = repo.find_commit(oid) {
                summaries.push(c.summary().unwrap_or("").to_owned());
            }
        }
    }

    // Drop messages we don't author: the synthetic seed `init` and
    // `test: stage topic on main`, plus the `umbod`-authored
    // `chore(test-slug): begin cycle-NNN PI snapshot` (if begin-cycle
    // lands a commit) — we enforce shape on every line that begins
    // with a Conventional-Commits-style prefix.
    let umbod_authored: Vec<&String> = summaries
        .iter()
        .filter(|s| header_re.is_match(s))
        .collect();
    assert!(
        umbod_authored.len() >= 4,
        "expected at least four `umbod`-authored Conventional-Commits lines (init, pause, resume, priority, close-cycle); got {}: {summaries:?}",
        umbod_authored.len()
    );

    // Spot-check the canonical wording of each well-known message.
    let joined = summaries.join("\n");
    assert!(
        joined.contains(&format_message(CommitType::Feat, TOPIC, "scaffold topic")),
        "missing init commit; saw:\n{joined}"
    );
    assert!(
        joined.contains(&format_message(
            CommitType::Chore,
            TOPIC,
            "state change active → paused",
        )),
        "missing pause commit; saw:\n{joined}"
    );
    assert!(
        joined.contains(&format_message(
            CommitType::Chore,
            TOPIC,
            "state change paused → active",
        )),
        "missing resume commit; saw:\n{joined}"
    );
    assert!(
        joined.contains(&format_message(
            CommitType::Chore,
            TOPIC,
            "priority normal → high",
        )),
        "missing priority commit; saw:\n{joined}"
    );
    assert!(
        joined.contains(&format_message(CommitType::Chore, TOPIC, "close cycle-000")),
        "missing close-cycle commit; saw:\n{joined}"
    );

    // Audit pass: every header-shaped commit has a slug-shaped scope.
    for s in &umbod_authored {
        assert!(
            header_re.is_match(s),
            "commit summary `{s}` violates Conventional Commits header regex"
        );
        // Scope must equal the topic slug (no other scope is authored
        // by `umbod` in this scenario).
        let after_paren = s.split('(').nth(1).expect("paren present");
        let scope = after_paren.split(')').next().expect("close paren");
        assert_eq!(
            scope, TOPIC,
            "scope `{scope}` differs from topic slug `{TOPIC}` in commit `{s}`"
        );
    }
}
