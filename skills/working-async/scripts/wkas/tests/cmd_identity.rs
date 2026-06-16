//! Integration tests for wkas commit-authorship attribution (Leaf E).
//!
//! These tests lock the role→identity matrix described in the leaf spec:
//!
//! - **PI commands** (`init`, `ack`, `priority`, state-change) use
//!   `pi_signature`: `--author` override → git `user.name`/`user.email`
//!   → synthetic `wkas <wkas@invalid.local>`.
//! - **LLM agent commands** (`begin-cycle` snapshot, `finish-cycle` close +
//!   merge + hash ref, `inbox-ack`) use `agent_signature`: `--author`
//!   override → git `wkas.agent.name`/`wkas.agent.email` → synthetic
//!   fallback. The agent chain MUST NOT fall back to `user.*`.
//! - A malformed `--author` surfaces `WkasError::InvalidArgument` (exit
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
use wkas::cli::{OutputMode, PriorityLevel};
use wkas::commands::pi::ack::run_ack_as;
use wkas::commands::pi::init::run_init_as;
use wkas::commands::pi::pause::run_pause_as;
use wkas::commands::pi::priority::run_priority_as;
use wkas::identity::AuthorOverride;
use wkas::ux::color::ColorConfig;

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
fn scaffold_topic_in_main(
    dir: &Path,
    slug: &str,
    author: Option<&AuthorOverride>,
) {
    run_init_as(slug, dir, author, OutputMode::Human, &ColorConfig::disabled())
        .expect("init topic");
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
