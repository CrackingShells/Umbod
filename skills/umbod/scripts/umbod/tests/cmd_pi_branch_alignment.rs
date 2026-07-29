//! Integration tests for the PI branch-alignment precondition.
//!
//! Every mutating PI subcommand (`ack`, `inbox`, `pause`, `resume`,
//! `reopen`, `close`, `priority`, `repair`) edits one of the four
//! protocol-canonical PI files (STATUS / INTENT / INBOX / QUESTIONS)
//! that live under `__threads__/<slug>/` on `main`. Invoking any of
//! these while `HEAD` points at a `topic/<slug>` branch would either
//! land the mutation on the wrong branch or commit on the topic
//! branch silently — both are protocol violations.
//!
//! Each test in this file scaffolds a temp repo, runs `umbod init` to
//! create a topic on `main`, checks out `topic/<slug>` to simulate the
//! runtime-spawned worktree HEAD, then invokes the PI handler in-process
//! and asserts the result is a [`UmbodError::Refused`] whose diagnostic
//! names `main` as the expected branch. These tests fail on any handler
//! that does not yet enforce the precondition (Step 1 of the leaf) and
//! flip to passing once `assert_head_on_main` is wired in (Step 3).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, PriorityLevel};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::close::run_close;
use umbod::commands::pi::inbox::run_inbox_append;
use umbod::commands::pi::init::run_init;
use umbod::commands::pi::pause::run_pause;
use umbod::commands::pi::priority::run_priority;
use umbod::commands::pi::reopen::run_reopen;
use umbod::cli::OutputMode;
use umbod::commands::pi::repair::run_repair_to_with_mode;
use umbod::cycles::cycle_dir_path;
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;
use umbod::commands::pi::resume::run_resume;
use umbod::ux::error::UmbodError;

const TOPIC: &str = "demo";

/// Initialise a fresh git repository with a single `main`-branch commit.
///
/// Mirrors the helper in `cmd_priority.rs` — set a deterministic
/// user.name/user.email so libgit2 commits succeed inside the temp
/// directory regardless of host git config, then rename the initial
/// branch to `main` if libgit2's default differs.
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

/// `true` when the `git` CLI is available on `PATH`.
///
/// Some PI handlers (e.g. `ack`'s commit step) probe the working tree
/// via libgit2 and do not need the CLI, but a few fixtures shell out
/// to `git` indirectly. We mirror the skip-pattern used by other test
/// files so CI on minimal containers without `git` does not fail.
fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// Scaffold a topic via `umbod init` then check `HEAD` out at
/// `topic/<slug>`. Returns `(tempdir, project_root)`.
///
/// Returns `None` (test skipped) if `git` is not on `PATH`.
///
/// The branch-alignment precondition expects PI commands to run on
/// `main`; this helper deliberately positions `HEAD` on
/// `topic/<slug>` so each invocation triggers the refusal that the
/// tests below assert.
fn setup_topic_on_branch(slug: &str) -> Option<(tempfile::TempDir, PathBuf)> {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return None;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    run_init(slug, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init");
    checkout_topic_branch(dir.path(), slug);
    let project_root = dir.path().to_path_buf();
    Some((dir, project_root))
}

/// Set `HEAD` to `refs/heads/topic/<slug>` and force-checkout that ref's
/// tree. Mirrors `git checkout topic/<slug>` without shelling out.
fn checkout_topic_branch(project_root: &Path, slug: &str) {
    let repo = Repository::open(project_root).expect("open project repo");
    let branch_ref = format!("refs/heads/topic/{slug}");
    repo.set_head(&branch_ref).expect("set HEAD to topic branch");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout topic branch HEAD");
}

/// Assert that `err` carries a `UmbodError::Refused` whose diagnostic
/// names `main` as the expected branch. The exact prose is not pinned
/// (the helper owns it) but every refusal must mention the policy so
/// the PI can self-correct without grepping source.
fn assert_refused_on_main(err: &anyhow::Error, subcommand: &str) {
    let refused = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("{subcommand}: expected UmbodError in chain, got: {err}"));
    assert!(
        matches!(refused, UmbodError::Refused(_)),
        "{subcommand}: expected UmbodError::Refused, got variant {refused:?}"
    );
    let msg = refused.to_string();
    assert!(
        msg.contains("main"),
        "{subcommand}: refusal must name `main`; got: {msg}"
    );
}

#[test]
fn pi_ack_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    let err = run_ack(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect_err("ack must refuse off main");
    assert_refused_on_main(&err, "ack");
}

#[test]
fn pi_inbox_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    let err = run_inbox_append(TOPIC, "note", None, &wt, OutputMode::Human, &ColorConfig::disabled())
        .expect_err("inbox must refuse off main");
    assert_refused_on_main(&err, "inbox");
}

#[test]
fn pi_pause_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    let err = run_pause(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect_err("pause must refuse off main");
    assert_refused_on_main(&err, "pause");
}

#[test]
fn pi_resume_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    // `resume` would normally also reject because the topic is `active`
    // (FSM rejects), but the branch-alignment refusal must fire first
    // and surface as `Refused` with the main-on-HEAD diagnostic.
    let err = run_resume(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect_err("resume must refuse off main");
    assert_refused_on_main(&err, "resume");
}

#[test]
fn pi_reopen_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    // Pass --confirm so the missing-flag refusal does not pre-empt the
    // branch-alignment check.
    let err = run_reopen(TOPIC, &wt, true, OutputMode::Human, &ColorConfig::disabled()).expect_err("reopen must refuse off main");
    assert_refused_on_main(&err, "reopen");
}

#[test]
fn pi_close_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    let err = run_close(TOPIC, &wt, OutputMode::Human, &ColorConfig::disabled()).expect_err("close must refuse off main");
    assert_refused_on_main(&err, "close");
}

#[test]
fn pi_priority_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    let err = run_priority(TOPIC, &wt, PriorityLevel::High, OutputMode::Human, &ColorConfig::disabled())
        .expect_err("priority must refuse off main");
    assert_refused_on_main(&err, "priority");
}

#[test]
fn pi_repair_refuses_on_topic_branch() {
    let Some((_dir, wt)) = setup_topic_on_branch(TOPIC) else { return };
    // Drive `run_repair_to_with_mode` rather than spawning a binary so the
    // test does not depend on global stdout. `--confirm == true` ensures the
    // branch-alignment refusal fires before any dry-run early return.
    let color = ColorConfig::disabled();
    let mut sink: Vec<u8> = Vec::new();
    let err = run_repair_to_with_mode(&wt, TOPIC, true, OutputMode::Human, &color, &mut sink)
        .expect_err("repair must refuse off main");
    assert_refused_on_main(&err, "repair");
}

// ---------------------------------------------------------------------------
// Step 1 additions: configurable working branch
// ---------------------------------------------------------------------------

/// Set `umbod.pi.branch` in the repo's git config.
fn set_pi_branch(dir: &Path, branch: &str) {
    let repo = Repository::open(dir).expect("open repo for config");
    repo.config()
        .expect("config")
        .set_str("umbod.pi.branch", branch)
        .expect("set umbod.pi.branch");
}

/// Create the named branch at the current HEAD and check it out.
fn create_and_checkout_branch(dir: &Path, branch: &str) {
    let repo = Repository::open(dir).expect("open repo");
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    if repo.find_branch(branch, git2::BranchType::Local).is_err() {
        repo.branch(branch, &head_commit, false).unwrap();
    }
    let branch_ref = format!("refs/heads/{branch}");
    repo.set_head(&branch_ref).expect("set HEAD to branch");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co))
        .expect("checkout branch HEAD");
}

/// When `umbod.pi.branch = dev`, an `inbox` command succeeds on `dev` and
/// is `E_REFUSED` (exit 7 / [`UmbodError::Refused`]) on `main`.
///
/// Asserts:
/// - HEAD on `dev` → `run_inbox_append` returns `Ok`.
/// - HEAD on `main` → returns `Err(UmbodError::Refused)` naming `dev`.
#[test]
fn gate_honors_configured_branch() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());

    // Scaffold a topic on `main` so the PI files exist.
    run_init(
        "cfg-topic",
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("init on main must succeed");

    // Configure working branch to `dev`.
    set_pi_branch(dir.path(), "dev");

    // Create and check out `dev` from the current HEAD (post-init main tip).
    create_and_checkout_branch(dir.path(), "dev");

    // On `dev` → must succeed.
    run_inbox_append(
        "cfg-topic",
        "test note",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("inbox must succeed on the configured working branch (dev)");

    // Check out `main` — PI command must now be refused because the
    // working branch is `dev`, not `main`.
    create_and_checkout_branch(dir.path(), "main");
    // Ensure HEAD is actually on main now.
    {
        let r = repo.head().unwrap();
        assert_eq!(
            r.shorthand(),
            Some("main"),
            "HEAD must be on main before the refusal check"
        );
    }

    let err = run_inbox_append(
        "cfg-topic",
        "second note",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("inbox must refuse on main when working branch is dev");

    // Refusal must name the configured branch (`dev`), not `main`.
    let refused = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"));
    assert!(
        matches!(refused, UmbodError::Refused(_)),
        "expected UmbodError::Refused, got: {refused:?}"
    );
    let msg = refused.to_string();
    assert!(
        msg.contains("dev"),
        "refusal must name the configured branch `dev`; got: {msg}"
    );

    // Drop the repo borrow so the `tempdir` does not assert on cleanup.
    drop(repo);
}

/// When `umbod.pi.branch` is NOT set, PI commands succeed on `main` and
/// are refused on `topic/<slug>` — the default-`main` behaviour is
/// preserved exactly.
///
/// Asserts:
/// - No git config key set → `run_inbox_append` succeeds on `main`.
/// - HEAD on `topic/<slug>` → refused, diagnostic names `main`.
#[test]
fn gate_defaults_to_main_when_unset() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    run_init(
        "default-topic",
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("init must succeed");

    // No `umbod.pi.branch` set — HEAD is on `main` after init → must succeed.
    run_inbox_append(
        "default-topic",
        "note on main",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("inbox must succeed on main when umbod.pi.branch is unset");

    // Check out `topic/<slug>` — must be refused naming `main`.
    checkout_topic_branch(dir.path(), "default-topic");

    let err = run_inbox_append(
        "default-topic",
        "note on topic",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("inbox must refuse on topic branch when working branch defaults to main");

    assert_refused_on_main(&err, "inbox");
}

// ---------------------------------------------------------------------------
// Regression suite addition: the inverse of `assert_refused_on_main` —
// a gated PI command succeeds immediately after `finish-cycle`, with no
// intervening manual `git checkout`.
// ---------------------------------------------------------------------------

/// Author the active cycle's `WORKLOG.md` in place with non-template
/// content, deliberately left UNCOMMITTED.
///
/// Mirrors `tests/cmd_finish_cycle.rs`'s fixture of the same name:
/// `finish-cycle` refuses when `WORKLOG.md` is still byte-identical to
/// the begin-cycle template, so any test driving `run_begin_cycle` →
/// `run_finish_cycle` must call this in between.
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

/// Every other test in this file exercises the REFUSAL half of the
/// branch-alignment precondition (`assert_refused_on_main` /
/// `assert_head_on_working_branch`). This test exercises the half the
/// R01 evidence report actually complained about: before
/// `finish-cycle`'s HEAD-realignment fix, a PI running a gated command
/// (like `inbox`) right after closing a cycle would hit exactly the
/// refusal these sibling tests pin — not because they were still on
/// `topic/<slug>` on purpose, but because nothing checked `main` back
/// out for them. Drive a full `begin-cycle` → `finish-cycle` cycle, with
/// NO manual `git checkout` anywhere in between or after, then assert
/// `inbox` (the cheapest gated command — no FSM-state precondition
/// beyond branch alignment, unlike `resume`/`reopen`/`close`) returns
/// `Ok`.
///
/// Fails if the merge-back's HEAD-realignment step
/// (`realign_head_to_pi_branch` in `src/commands/llm/finish_cycle.rs`)
/// regresses: HEAD would stay on `topic/cycle-topic` and `inbox` would
/// return `Err(UmbodError::Refused)`, exactly like
/// `gate_defaults_to_main_when_unset` above.
#[test]
fn gated_command_succeeds_immediately_after_finish_cycle() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    run_init(
        "cycle-topic",
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("init must succeed");

    // `run_init` scaffolds a fresh topic in `needs-pi-review` (it awaits
    // the PI's first ack before a cycle can begin); `run_ack` is itself a
    // gated PI command, so it must run BEFORE the checkout below, while
    // HEAD is still on `main`. `needs-pi-review` -> `pi-reviewed`;
    // `begin-cycle` then consumes `pi-reviewed` -> `active`.
    run_ack(
        "cycle-topic",
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("ack must succeed on main");

    checkout_topic_branch(dir.path(), "cycle-topic");

    run_begin_cycle(
        dir.path(),
        "cycle-topic",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed");
    author_worklog(dir.path(), "cycle-topic", 0);

    let args = FinishCycleArgs {
        topic: "cycle-topic".to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    };
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    // No manual `git checkout` here — this is the point of the test.
    // `finish-cycle`'s merge-back must already have realigned HEAD onto
    // `main` for this to succeed.
    run_inbox_append(
        "cycle-topic",
        "note filed right after finish-cycle, no manual checkout",
        None,
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect(
        "a gated PI command must succeed immediately after finish-cycle with no \
         intervening manual checkout",
    );
}
