//! Integration tests for `umbod validate` and `umbod repair`
//! (Step 3 of cmd-pi-read).

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::repair::run_repair_to_with_mode;
use umbod::commands::pi::validate::run_validate_to_with_mode;
use umbod::ux::color::ColorConfig;

/// Initialise a fresh repo at `dir` with one `main` commit so
/// `validate_project` can `Repository::discover()` it. The branch is
/// renamed to `main` after the initial commit so `umbod repair`'s
/// HEAD-on-`main` precondition (added by the `pi_branch_alignment`
/// leaf) is satisfied regardless of the host git's
/// `init.defaultBranch` setting.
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

fn run_validate_str(
    root: &Path,
    fix: bool,
    confirm: bool,
    json: bool,
) -> (i32, String) {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    let code = run_validate_to_with_mode(root, fix, confirm, mode, &color, &mut buf)
        .expect("validate must succeed");
    (code, String::from_utf8(buf).unwrap())
}

fn run_repair_str(root: &Path, slug: &str, confirm: bool, json: bool) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_repair_to_with_mode(root, slug, confirm, mode, &color, &mut buf)
        .expect("repair must succeed");
    String::from_utf8(buf).unwrap()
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

    let (code, out) = run_validate_str(dir.path(), false, false, false);
    assert_eq!(code, 0, "clean project must exit 0");
    // New view-based human output: per-topic Section with "clean" Severity::Ok word.
    assert!(
        out.contains("clean") || out.contains("alpha"),
        "expected clean/topic in output: {out}"
    );
}

#[test]
fn cmd_validate_returns_one_when_violations_remain_no_fix() {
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

    let (code, out) = run_validate_str(dir.path(), false, false, false);
    assert_eq!(code, 1, "violations must trigger exit 1: {out}");
    // New view-based human output: Severity::Bad with violation code text.
    assert!(
        out.contains("missing-pi-file") || out.contains("FAIL"),
        "{out}"
    );
}

#[test]
fn cmd_validate_dry_run_prints_plan_no_writes() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "broken");
    let inbox = dir.path().join("__threads__").join("broken").join("INBOX.md");
    fs::remove_file(&inbox).unwrap();

    let (code, out) = run_validate_str(dir.path(), true, false, false);
    assert_eq!(code, 0, "dry-run fix must exit 0");
    assert!(
        out.contains("would fix") || out.contains("dry-run"),
        "expected dry-run banner: {out}"
    );
    // INBOX should still be missing — dry run never writes.
    assert!(!inbox.exists(), "dry-run must not write");
}

#[test]
fn cmd_validate_fix_confirm_recreates_missing_pi_files() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "broken");
    let inbox = dir.path().join("__threads__").join("broken").join("INBOX.md");
    fs::remove_file(&inbox).unwrap();

    let (code, _) = run_validate_str(dir.path(), true, true, false);
    assert_eq!(code, 0);
    assert!(inbox.exists(), "INBOX.md should have been recreated");
    let body = fs::read_to_string(&inbox).unwrap();
    assert!(body.contains("# Inbox"));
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

    let (_code, raw) = run_validate_str(dir.path(), false, false, true);
    let parsed: Value = serde_json::from_str(&raw).expect("validate --json must parse");
    // The cmd_ux_polish leaf reshaped the no-fix `--json` output into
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

#[test]
fn cmd_validate_fix_confirm_json_returns_summary() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "broken");
    fs::remove_file(
        dir.path().join("__threads__").join("broken").join("QUESTIONS.md"),
    )
    .unwrap();

    let (code, raw) = run_validate_str(dir.path(), true, true, true);
    assert_eq!(code, 0);
    let parsed: Value = serde_json::from_str(&raw).expect("fix --json must parse");
    assert_eq!(parsed["dry_run"], false);
    assert!(!parsed["fixes_applied"].as_array().unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// repair
// ---------------------------------------------------------------------------

#[test]
fn cmd_repair_dry_run_lists_actions() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "fixme");
    fs::remove_file(
        dir.path().join("__threads__").join("fixme").join("INBOX.md"),
    )
    .unwrap();

    let out = run_repair_str(dir.path(), "fixme", false, false);
    assert!(out.contains("dry-run"));
    assert!(out.contains("would"));
    assert!(out.contains("INBOX.md"));
    // INBOX was NOT recreated.
    assert!(!dir
        .path()
        .join("__threads__")
        .join("fixme")
        .join("INBOX.md")
        .exists());
}

#[test]
fn cmd_repair_confirm_creates_intent_placeholder() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "noplan");
    let intent = dir.path().join("__threads__").join("noplan").join("INTENT.md");
    fs::remove_file(&intent).unwrap();

    let out = run_repair_str(dir.path(), "noplan", true, false);
    assert!(out.contains("repaired") || out.contains("fixed"));
    assert!(intent.exists(), "INTENT.md placeholder must be written");
    let body = fs::read_to_string(&intent).unwrap();
    assert!(body.contains("# Brief"));
    assert!(body.contains("<PI fills this in>"));
}

#[test]
fn cmd_repair_unknown_topic_errors() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "exists");

    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    let err = run_repair_to_with_mode(
        dir.path(),
        "ghost",
        false,
        OutputMode::Human,
        &color,
        &mut buf,
    )
    .unwrap_err();
    assert!(err.to_string().contains("not found"));
    // `repair`'s report lookup filters an already-computed
    // `Vec<ValidationReport>` — it is NOT `shared::find_topic`, but it
    // must still surface the documented E_NOTFOUND/4 rather than
    // falling through to the generic E_INTERNAL/15 fallback.
    common::expect_not_found(&err);
}

/// `repair`'s `validate_project` call (distinct from the report-lookup
/// case above) must also map a missing `__threads__/` to the
/// documented E_NOTFOUND/4 via the new `From<ValidateError>` ->
/// `From<TopicsError>` delegation, not the generic E_INTERNAL/15
/// fallback.
#[test]
fn cmd_repair_threads_root_missing_maps_to_notfound() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    // No `__threads__/` directory created at all.

    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    let err = run_repair_to_with_mode(
        dir.path(),
        "ghost",
        true,
        OutputMode::Human,
        &color,
        &mut buf,
    )
    .expect_err("repair must fail when __threads__/ is absent");
    common::expect_not_found(&err);
}

#[test]
fn cmd_repair_json_mode_returns_action_list() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "withjson");
    fs::remove_file(
        dir.path()
            .join("__threads__")
            .join("withjson")
            .join("QUESTIONS.md"),
    )
    .unwrap();

    let raw = run_repair_str(dir.path(), "withjson", false, true);
    let parsed: Value = serde_json::from_str(&raw).expect("repair --json must parse");
    assert_eq!(parsed["topic"], "withjson");
    assert_eq!(parsed["dry_run"], true);
    let actions = parsed["actions"].as_array().unwrap();
    assert!(!actions.is_empty(), "expected at least one action");
}

/// Ripple-integrity leaf (D6/D13): `question-strike-drift` is
/// detection-only — `plan_repair` must never route it to an action, so
/// `umbod repair --confirm` leaves a strike/tombstone mismatch
/// byte-for-byte untouched even when live-applying every OTHER pending
/// fix. This is the repair-side half of "detection-only, no auto-fix
/// arm"; `validate_checks.rs` pins the detection itself.
#[test]
fn cmd_repair_confirm_leaves_strike_drift_byte_identical() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_clean_topic(dir.path(), "drifted");
    let topic_dir = dir.path().join("__threads__").join("drifted");
    let questions_path = topic_dir.join("QUESTIONS.md");
    let drifted_content = "# Questions\n\n## Q-001 ~~is this struck?~~\n*answer:*\n\n";
    fs::write(&questions_path, drifted_content).unwrap();
    // Also delete INTENT.md so the SAME repair --confirm call has a
    // real, auto-fixable action to apply alongside the no-op — proving
    // the skip is deliberate, not just "nothing ran".
    fs::remove_file(topic_dir.join("INTENT.md")).unwrap();

    let before = fs::read(&questions_path).unwrap();
    let out = run_repair_str(dir.path(), "drifted", true, false);

    assert!(
        out.contains("repaired") || out.contains("fixed"),
        "INTENT.md placeholder must still be applied: {out}",
    );
    assert!(
        !out.contains("question-strike-drift"),
        "question-strike-drift must never appear as an applied action: {out}",
    );

    let after = fs::read(&questions_path).unwrap();
    assert_eq!(
        before, after,
        "QUESTIONS.md must be byte-identical after `repair --confirm` — \
         strike/tombstone drift is detection-only",
    );
}
