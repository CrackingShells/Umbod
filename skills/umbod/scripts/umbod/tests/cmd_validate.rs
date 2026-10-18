//! Integration tests for `umbod validate` (the read-only detector).

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::validate::run_validate_to_with_mode;
use umbod::ux::color::ColorConfig;

/// Initialise a fresh repo at `dir` with one `main` commit so
/// `validate_project` can `Repository::discover()` it. The branch is
/// renamed to `main` after the initial commit so the fixture does not
/// depend on the host git's `init.defaultBranch` setting.
fn init_repo(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    let mut idx = repo.index().expect("index");
    idx.add_path(Path::new("README.md")).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    drop(tree);
    drop(idx);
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

/// Create a clean topic with all four required files + non-empty INTENT.
///
/// `umbod validate` no longer consults the current branch (the former
/// branch-alignment check was relocated to `umbod begin-cycle` as a
/// precondition), so this fixture only seeds the on-disk layout. HEAD
/// can stay wherever `init_repo` left it.
fn make_clean_topic(root: &Path, slug: &str) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!(
            "---\n\
             topic: {slug}\n\
             state: active\n\
             priority: normal\n\
             review_cadence: per-cycle\n\
             stall_threshold: 3\n\
             ---\n\
             body\n",
        ),
    )
    .unwrap();
    fs::write(
        topic_dir.join("INTENT.md"),
        format!("# Brief\n\nbrief for {slug}\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

fn run_validate_str(root: &Path, json: bool) -> (i32, String) {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    let code = run_validate_to_with_mode(root, mode, &color, &mut buf)
        .expect("validate must succeed");
    (code, String::from_utf8(buf).unwrap())
}

// ---------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------

#[test]
fn cmd_validate_clean_project_exits_zero_with_ok_summary() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "alpha");

    let (code, out) = run_validate_str(dir.path(), false);
    assert_eq!(code, 0, "clean project must exit 0");
    // New view-based human output: per-topic Section with "clean" Severity::Ok word.
    assert!(
        out.contains("clean") || out.contains("alpha"),
        "expected clean/topic in output: {out}"
    );
}

#[test]
fn cmd_validate_returns_one_when_violations_remain() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "broken");
    // Delete INBOX.md to trigger MissingPiFile.
    fs::remove_file(
        dir.path().join("__threads__").join("broken").join("INBOX.md"),
    )
    .unwrap();

    let (code, out) = run_validate_str(dir.path(), false);
    assert_eq!(code, 1, "violations must trigger exit 1: {out}");
    // New view-based human output: Severity::Bad with violation code text.
    assert!(
        out.contains("missing-pi-file") || out.contains("FAIL"),
        "{out}"
    );
}

#[test]
fn cmd_validate_json_mode_emits_aggregate_envelope() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "ok");

    let (_code, raw) = run_validate_str(dir.path(), true);
    let parsed: Value = serde_json::from_str(&raw).expect("validate --json must parse");
    // The cmd_ux_polish leaf reshaped the `--json` output into
    // an aggregate envelope with `reports` (per-topic) plus a flat
    // `violations` and total `checks_run`. The legacy per-topic array
    // is still surfaced under `reports`.
    assert!(parsed.is_object(), "validate --json must be an object: {parsed}");
    let reports = parsed["reports"].as_array().expect("reports array");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0]["topic"], "ok");
    assert!(parsed["violations"].is_array());
    assert!(parsed["checks_run"].is_number());
}

/// A missing `__threads__/` must map to the documented E_NOTFOUND/4 via
/// the `From<ValidateError>` -> `From<TopicsError>` delegation, not the
/// generic E_INTERNAL/15 fallback. (Repurposed from a test of the
/// retired subcommand: `validate_project`'s error mapping
/// must stay pinned through a real handler.)
#[test]
fn cmd_validate_threads_root_missing_maps_to_notfound() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    // No `__threads__/` directory created at all.

    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    let err = run_validate_to_with_mode(dir.path(), OutputMode::Human, &color, &mut buf)
        .expect_err("validate must fail when __threads__/ is absent");
    common::expect_not_found(&err);
}

/// A tagged cycle whose `refs/umbod/cycle-hashes` ref is absent (a clone
/// fetches tags, not `refs/umbod/*`) yields an advisory and exit 0: the
/// installed hook is `exec umbod validate`, so any other exit code would
/// block every commit in the clone.
#[test]
fn cmd_validate_missing_hash_ref_advisory_exits_zero() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "alpha");
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    umbod::git_ops::tag_cycle(&repo, "alpha", 0, head).unwrap();
    assert!(
        repo.find_reference("refs/umbod/cycle-hashes/alpha/000").is_err(),
        "fixture precondition: the hash ref must be absent"
    );

    let (code, out) = run_validate_str(dir.path(), false);
    assert_eq!(code, 0, "an advisory must not change the exit code: {out}");
    assert!(out.contains("note:"), "{out}");
    assert!(!out.contains("cycle-dir-hash-drift"), "{out}");

    let (code, raw) = run_validate_str(dir.path(), true);
    assert_eq!(code, 0);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["violations"], serde_json::json!([]));
    assert_eq!(parsed["advisories"].as_array().map(Vec::len), Some(1), "{raw}");
}
