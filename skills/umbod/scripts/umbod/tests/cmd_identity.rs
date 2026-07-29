//! Integration tests for umbod commit-authorship attribution (Leaf E).
//!
//! These tests lock the role→identity matrix described in the leaf spec:
//!
//! - **PI commands** (`init`, `ack`, `priority`, state-change) use
//!   `pi_signature`: `--author` override → git `user.name`/`user.email`
//!   → synthetic `umbod <umbod@invalid.local>`.
//! - **LLM agent commands** (`begin-cycle` snapshot, `finish-cycle` close +
//!   merge + hash ref, `inbox-ack`) use `agent_signature`: `--author`
//!   override → git `umbod.agent.name`/`umbod.agent.email` → synthetic
//!   fallback. The agent chain MUST NOT fall back to `user.*`.
//! - A malformed `--author` surfaces `UmbodError::InvalidArgument` (exit
//!   code `E_ARGUMENT` = 8).
//!
//! Invocation style: direct `run_*_as` library calls with
//! `Some(&AuthorOverride{…})` for override cases; `None` for config-
//! driven cases. No binary spawning for the lib-level tests; the
//! malformed-override test also uses the lib surface.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode, PriorityLevel};
use umbod::commands::llm::begin_cycle::run_begin_cycle_as;
use umbod::commands::llm::finish_cycle::{run_finish_cycle_as, FinishCycleArgs};
use umbod::commands::llm::inbox_ack::{entry_digest, run_inbox_ack_as, split_entries};
use umbod::commands::pi::ack::run_ack_as;
use umbod::commands::pi::init::run_init_as;
use umbod::commands::pi::pause::run_pause_as;
use umbod::commands::pi::priority::run_priority_as;
use umbod::cycles::cycle_dir_path;
use umbod::git_ops::{cycle_tag_name, snapshot_ref_name};
use umbod::identity::AuthorOverride;
use umbod::topics::append_inbox;
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;
use umbod::ux::error::UmbodError;

// ---------------------------------------------------------------------------
// Shared fixtures
// ---------------------------------------------------------------------------

/// Initialise a fresh git repo at `dir` with one commit on `main`.
///
/// Sets `user.name`/`user.email` to the supplied PI identity so every
/// subsequent PI command picks them up from config.
fn init_repo(dir: &Path, user_name: &str, user_email: &str) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", user_name).unwrap();
        cfg.set_str("user.email", user_email).unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now(user_name, user_email).unwrap();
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

/// Scaffold a topic in a repo already on `main`.
///
/// Uses `run_init_as` with the supplied author (or `None`). The repo
/// is left with HEAD on `main`.
///
/// NOT moved to `tests/common`: this delegates to production
/// `run_init_as` rather than hand-writing the four PI files, which is
/// what makes it usable for identity-attribution tests. Genuinely
/// different from every other `scaffold_topic_*` copy in the suite, not
/// just a naming collision.
fn scaffold_topic_in_main(
    dir: &Path,
    slug: &str,
    author: Option<&AuthorOverride>,
) {
    run_init_as(slug, dir, author, OutputMode::Human, &ColorConfig::disabled())
        .expect("init topic");
}

/// Write a synthetic STATUS.md / INTENT.md / INBOX.md / QUESTIONS.md
/// under `__threads__/<slug>/` and commit them on the current branch.
/// Used by LLM-cycle tests to set up a topic in a repo that already
/// has `user.*` and optionally `umbod.agent.*` configured.
///
/// NOT moved to `tests/common`: takes an explicit `(user_name,
/// user_email)` pair BECAUSE this suite tests identity attribution.
/// Routing it through `common::commit_workdir`'s hardcoded
/// `umbod-test` identity would silently strip that coverage — see
/// `common::commit_workdir`'s doc comment for the mirror of this note.
fn scaffold_topic_manually(dir: &Path, slug: &str, user_name: &str, user_email: &str) {
    let topic_dir = dir.join("__threads__").join(slug);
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
         {slug}: scaffold\n",
    );
    fs::write(topic_dir.join("STATUS.md"), &status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    // Write a gitignore so finish-cycle's L3 gate is satisfied.
    let gitignore = ".umbod/\ndraft.md\n";
    fs::write(dir.join(".gitignore"), gitignore).unwrap();
    commit_workdir(dir, user_name, user_email, "test: scaffold topic");
}

/// Stage every modified/untracked file and commit with the given identity.
///
/// NOT moved to `tests/common`: takes an explicit `(name, email)` pair
/// BECAUSE this suite tests identity attribution. Routing it through
/// `common::commit_workdir`'s hardcoded `umbod-test <umbod-test@invalid.local>`
/// identity would silently strip that coverage.
fn commit_workdir(dir: &Path, name: &str, email: &str, summary: &str) {
    let repo = git2::Repository::open(dir).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .expect("add_all");
    idx.write().expect("write index");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now(name, email).unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .expect("commit");
}

/// Switch HEAD to `topic/<slug>` (creating the branch from current HEAD
/// when it does not already exist). Required before `run_begin_cycle_as`.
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

/// Resolve the HEAD commit author `(name, email)`.
fn head_author(repo: &Repository) -> (String, String) {
    let commit = repo.head().unwrap().peel_to_commit().unwrap();
    let author = commit.author();
    (
        author.name().unwrap_or("").to_owned(),
        author.email().unwrap_or("").to_owned(),
    )
}

/// Resolve the commit author `(name, email)` for the commit a ref points at.
fn ref_author(repo: &Repository, ref_name: &str) -> (String, String) {
    let reference = repo
        .find_reference(ref_name)
        .unwrap_or_else(|e| panic!("ref `{ref_name}` not found: {e}"));
    let commit = reference
        .peel_to_commit()
        .unwrap_or_else(|e| panic!("ref `{ref_name}` does not peel to commit: {e}"));
    let author = commit.author();
    (
        author.name().unwrap_or("").to_owned(),
        author.email().unwrap_or("").to_owned(),
    )
}

/// Build a `FinishCycleArgs` for the test slug with sensible defaults.
fn finish_args(slug: &str) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "continue work".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    }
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

// ---------------------------------------------------------------------------
// Step 1: PI-command commit authorship
// ---------------------------------------------------------------------------

/// Assert that `init`, `ack`, `priority`, and a state-change (`pause`)
/// commit are all attributed to the PI's configured `user.*` identity.
#[test]
fn pi_commands_use_user_config() {
    // Skip when git CLI is not available (mirrors the pattern in
    // cmd_priority.rs / cmd_state_transitions.rs). `run_init_as` calls
    // a pre-commit hook install that shells out during the process; the
    // hook itself is libgit2-based so this is defensive.
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }

    let dir = tempdir().unwrap();
    let pi_name = "PI Human";
    let pi_email = "pi@example.com";
    let _repo = init_repo(dir.path(), pi_name, pi_email);
    let slug = "idtest";

    // -- init commit --------------------------------------------------------
    scaffold_topic_in_main(dir.path(), slug, None);
    let repo = Repository::open(dir.path()).unwrap();
    let (init_name, init_email) = head_author(&repo);
    assert_eq!(init_name, pi_name, "init commit must carry user.name");
    assert_eq!(init_email, pi_email, "init commit must carry user.email");

    // -- ack commit ---------------------------------------------------------
    // Edit INTENT.md so ack has a pending change to commit.
    let intent_path = dir.path().join("__threads__").join(slug).join("INTENT.md");
    fs::write(&intent_path, "# Brief\n\nedited intent\n").unwrap();
    run_ack_as(slug, dir.path(), None, OutputMode::Human, &ColorConfig::disabled())
        .expect("ack must succeed");
    let (ack_name, ack_email) = head_author(&repo);
    assert_eq!(ack_name, pi_name, "ack commit must carry user.name");
    assert_eq!(ack_email, pi_email, "ack commit must carry user.email");

    // -- priority commit ----------------------------------------------------
    run_priority_as(
        slug,
        dir.path(),
        PriorityLevel::High,
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("priority must succeed");
    let (prio_name, prio_email) = head_author(&repo);
    assert_eq!(prio_name, pi_name, "priority commit must carry user.name");
    assert_eq!(prio_email, pi_email, "priority commit must carry user.email");

    // -- state-change commit (pause) ----------------------------------------
    run_pause_as(slug, dir.path(), None, OutputMode::Human, &ColorConfig::disabled())
        .expect("pause must succeed");
    let (pause_name, pause_email) = head_author(&repo);
    assert_eq!(pause_name, pi_name, "pause commit must carry user.name");
    assert_eq!(pause_email, pi_email, "pause commit must carry user.email");
}

/// Assert that an explicit `--author` override on a PI command wins over
/// the repo-configured `user.*` identity.
#[test]
fn pi_command_author_override() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }

    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path(), "PI Human", "pi@example.com");
    let slug = "overtest";

    let ovr = AuthorOverride {
        name: "Override Author".to_owned(),
        email: "ovr@example.com".to_owned(),
    };

    // Use the override on init.
    scaffold_topic_in_main(dir.path(), slug, Some(&ovr));
    let repo = Repository::open(dir.path()).unwrap();
    let (init_name, init_email) = head_author(&repo);
    assert_eq!(
        init_name, "Override Author",
        "init with --author override must use override name"
    );
    assert_eq!(
        init_email, "ovr@example.com",
        "init with --author override must use override email"
    );

    // Use the override on ack.
    let intent_path = dir.path().join("__threads__").join(slug).join("INTENT.md");
    fs::write(&intent_path, "# Brief\n\noverride edit\n").unwrap();
    let ack_ovr = AuthorOverride {
        name: "Ack Override".to_owned(),
        email: "ack@example.com".to_owned(),
    };
    run_ack_as(
        slug,
        dir.path(),
        Some(&ack_ovr),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("ack with override must succeed");
    let repo = Repository::open(dir.path()).unwrap();
    let (ack_name, ack_email) = head_author(&repo);
    assert_eq!(ack_name, "Ack Override", "ack override name must win");
    assert_eq!(ack_email, "ack@example.com", "ack override email must win");
}

// ---------------------------------------------------------------------------
// Step 2: Agent-command authorship + fallback isolation
// ---------------------------------------------------------------------------

/// Assert that `begin-cycle`, `finish-cycle`, and `inbox-ack` commits are
/// all attributed to `umbod.agent.*` when both `user.*` and `umbod.agent.*`
/// are set. Covers: snapshot ref, close-cycle commit, merge-back commit,
/// cycle-hash ref, inbox-ack commit.
#[test]
fn agent_commands_use_umbod_agent_config() {
    let dir = tempdir().unwrap();
    let slug = "agenttest";

    // Configure both user.* (PI) and umbod.agent.* (agent) — distinct identities.
    let repo = init_repo(dir.path(), "PI Human", "pi@example.com");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("umbod.agent.name", "Claude Agent").unwrap();
        cfg.set_str("umbod.agent.email", "agent@example.com").unwrap();
    }

    scaffold_topic_manually(dir.path(), slug, "PI Human", "pi@example.com");

    // Seed an inbox entry before begin-cycle so we can ack it.
    let topics = enumerate_topics(dir.path()).unwrap();
    let topic = topics.iter().find(|t| t.slug == slug).unwrap().clone();
    append_inbox(&topic, "ts-1\ntest entry\n\n").unwrap();
    commit_workdir(dir.path(), "PI Human", "pi@example.com", "pi: seed inbox");

    // Create `topic/<slug>` branch and switch HEAD onto it for begin-cycle.
    checkout_topic_branch(&repo, slug);

    // -- begin-cycle: snapshot ref ------------------------------------------
    run_begin_cycle_as(
        dir.path(),
        slug,
        false,
        false,
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed");

    let snap_ref = snapshot_ref_name(slug, 0);
    let (snap_name, snap_email) = ref_author(&repo, &snap_ref);
    assert_eq!(
        snap_name, "Claude Agent",
        "snapshot ref commit must use umbod.agent.name"
    );
    assert_eq!(
        snap_email, "agent@example.com",
        "snapshot ref commit must use umbod.agent.email"
    );

    // -- inbox-ack: audit-trail commit --------------------------------------
    let inbox_content = fs::read_to_string(
        dir.path().join("__threads__").join(slug).join("INBOX.md"),
    )
    .unwrap();
    let entries = split_entries(&inbox_content);
    assert!(!entries.is_empty(), "inbox must have at least one entry");
    let h = entry_digest(&entries[0]);

    run_inbox_ack_as(
        slug,
        &[h],
        dir.path(),
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("inbox-ack must succeed");

    let (ack_name, ack_email) = head_author(&repo);
    assert_eq!(
        ack_name, "Claude Agent",
        "inbox-ack commit must use umbod.agent.name"
    );
    assert_eq!(
        ack_email, "agent@example.com",
        "inbox-ack commit must use umbod.agent.email"
    );

    // -- finish-cycle: close commit + merge-back + cycle-hash ref -----------
    author_worklog(dir.path(), slug, 0);
    let args = finish_args(slug);
    run_finish_cycle_as(&args, dir.path(), None).expect("finish-cycle must succeed");

    // HEAD is still on topic/<slug> after finish-cycle; that tip is the
    // close-cycle commit.
    let (close_name, close_email) = head_author(&repo);
    assert_eq!(
        close_name, "Claude Agent",
        "close-cycle commit must use umbod.agent.name"
    );
    assert_eq!(
        close_email, "agent@example.com",
        "close-cycle commit must use umbod.agent.email"
    );

    // The merge-back commit is the tip of main.
    let main_commit = repo
        .find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap();
    let merge_author = main_commit.author();
    assert_eq!(
        merge_author.name().unwrap_or(""),
        "Claude Agent",
        "merge-back commit must use umbod.agent.name"
    );
    assert_eq!(
        merge_author.email().unwrap_or(""),
        "agent@example.com",
        "merge-back commit must use umbod.agent.email"
    );
    assert_eq!(
        main_commit.parent_count(),
        2,
        "merge-back must be a 2-parent commit"
    );

    // The cycle-hash ref commit.
    let hash_ref = umbod::cycles::cycle_hash_ref_name(slug, 0);
    let (hash_name, hash_email) = ref_author(&repo, &hash_ref);
    assert_eq!(
        hash_name, "Claude Agent",
        "cycle-hash ref commit must use umbod.agent.name"
    );
    assert_eq!(
        hash_email, "agent@example.com",
        "cycle-hash ref commit must use umbod.agent.email"
    );

    // Verify the cycle tag points to a commit with agent authorship.
    let tag_name = cycle_tag_name(slug, 0);
    let tag_ref = format!("refs/tags/{tag_name}");
    let tag_commit = repo
        .find_reference(&tag_ref)
        .unwrap()
        .peel_to_commit()
        .unwrap();
    let tag_author = tag_commit.author();
    assert_eq!(
        tag_author.name().unwrap_or(""),
        "Claude Agent",
        "tagged cycle commit must carry agent authorship"
    );
}

/// Assert that an explicit `--author` override on agent commands wins over
/// the `umbod.agent.*` git-config identity.
#[test]
fn agent_command_author_override() {
    let dir = tempdir().unwrap();
    let slug = "agentovrtest";

    let repo = init_repo(dir.path(), "PI Human", "pi@example.com");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("umbod.agent.name", "Claude Agent").unwrap();
        cfg.set_str("umbod.agent.email", "agent@example.com").unwrap();
    }

    scaffold_topic_manually(dir.path(), slug, "PI Human", "pi@example.com");
    checkout_topic_branch(&repo, slug);

    let ovr = AuthorOverride {
        name: "Custom Agent".to_owned(),
        email: "custom@example.com".to_owned(),
    };

    // begin-cycle with override.
    run_begin_cycle_as(
        dir.path(),
        slug,
        false,
        false,
        Some(&ovr),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle with override must succeed");

    let snap_ref = snapshot_ref_name(slug, 0);
    let (snap_name, snap_email) = ref_author(&repo, &snap_ref);
    assert_eq!(
        snap_name, "Custom Agent",
        "snapshot ref with --author override must carry override name"
    );
    assert_eq!(
        snap_email, "custom@example.com",
        "snapshot ref with --author override must carry override email"
    );

    // finish-cycle with a different override.
    author_worklog(dir.path(), slug, 0);
    let args = finish_args(slug);
    let ovr2 = AuthorOverride {
        name: "Finish Override".to_owned(),
        email: "finish@example.com".to_owned(),
    };
    run_finish_cycle_as(&args, dir.path(), Some(&ovr2))
        .expect("finish-cycle with override must succeed");

    let (close_name, close_email) = head_author(&repo);
    assert_eq!(
        close_name, "Finish Override",
        "close-cycle commit with --author override must carry override name"
    );
    assert_eq!(
        close_email, "finish@example.com",
        "close-cycle commit with --author override must carry override email"
    );
}

/// Assert that when `user.*` is set but `umbod.agent.*` is NOT set, agent
/// commands fall back to the synthetic `umbod <umbod@invalid.local>` identity
/// and do NOT use the PI's `user.*` identity.
#[test]
fn agent_fallback_is_umbod_not_user() {
    let dir = tempdir().unwrap();
    let slug = "fallbacktest";

    // Only configure user.* — umbod.agent.* deliberately left unset.
    let repo = init_repo(dir.path(), "PI Human", "pi@example.com");

    scaffold_topic_manually(dir.path(), slug, "PI Human", "pi@example.com");
    checkout_topic_branch(&repo, slug);

    run_begin_cycle_as(
        dir.path(),
        slug,
        false,
        false,
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed even without umbod.agent.*");

    // Snapshot ref commit must be synthetic `umbod`, NOT the PI.
    let snap_ref = snapshot_ref_name(slug, 0);
    let (snap_name, snap_email) = ref_author(&repo, &snap_ref);
    assert_ne!(
        snap_name, "PI Human",
        "agent snapshot commit must NOT leak user.name into the agent chain"
    );
    assert_ne!(
        snap_email, "pi@example.com",
        "agent snapshot commit must NOT leak user.email into the agent chain"
    );
    assert_eq!(
        snap_name, "umbod",
        "agent snapshot commit must use the synthetic umbod fallback name"
    );
    assert_eq!(
        snap_email, "umbod@invalid.local",
        "agent snapshot commit must use the synthetic umbod fallback email"
    );

    // finish-cycle close commit must also be synthetic umbod.
    author_worklog(dir.path(), slug, 0);
    let args = finish_args(slug);
    run_finish_cycle_as(&args, dir.path(), None).expect("finish-cycle must succeed");

    let (close_name, close_email) = head_author(&repo);
    assert_ne!(
        close_name, "PI Human",
        "close-cycle commit must NOT carry user.name when umbod.agent.* is unset"
    );
    assert_eq!(
        close_name, "umbod",
        "close-cycle commit must fall back to synthetic umbod name"
    );
    assert_eq!(
        close_email, "umbod@invalid.local",
        "close-cycle commit must fall back to synthetic umbod email"
    );
}

// ---------------------------------------------------------------------------
// Step 3: Malformed --author rejection
// ---------------------------------------------------------------------------

/// Assert that a malformed `--author` string (no `<email>` bracket pair)
/// surfaces `UmbodError::InvalidArgument` (code `E_ARGUMENT`, exit code 8).
///
/// `AuthorOverride::parse` is the single parse gateway shared by both the
/// lib and binary surfaces; testing it directly is sufficient and avoids the
/// overhead of a full topic scaffold for each shape.
#[test]
fn malformed_author_is_e_argument() {
    let err = AuthorOverride::parse("no-brackets")
        .expect_err("malformed --author must return Err");

    // The error chain must carry a UmbodError::InvalidArgument.
    let umbod_err = err
        .downcast_ref::<UmbodError>()
        .expect("error must downcast to UmbodError; got a plain anyhow");
    assert_eq!(
        umbod_err.code(),
        "E_ARGUMENT",
        "malformed --author must map to E_ARGUMENT, got: {}",
        umbod_err.code()
    );
    assert_eq!(
        umbod_err.exit_code(),
        8,
        "E_ARGUMENT exit code must be 8, got: {}",
        umbod_err.exit_code()
    );

    // Verify a representative sample of other malformed shapes all map
    // to E_ARGUMENT consistently.
    for bad in ["", "<no-name@example.com>", "Name <>", "Name <"] {
        let parse_result = AuthorOverride::parse(bad);
        let e = parse_result
            .expect_err(&format!("expected Err for malformed input {bad:?}"));
        let w = e
            .downcast_ref::<UmbodError>()
            .unwrap_or_else(|| panic!("expected UmbodError for input {bad:?}"));
        assert_eq!(
            w.code(),
            "E_ARGUMENT",
            "malformed input {bad:?} must map to E_ARGUMENT"
        );
    }
}
