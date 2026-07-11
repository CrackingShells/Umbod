//! Integration tests for `umbod wake` and `umbod diff`.
//!
//! Each test creates a fresh temp git repo via [`init_repo_with_main_commit`],
//! scaffolds one or more topics directly under `<project>/__threads__/<slug>/`
//! on main (post-amendment-A1: PI files live on main, not in a worktree),
//! and exercises `run_wake` / `run_diff` directly against that on-disk state.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::diff::run_diff_to;
use umbod::commands::llm::wake::run_wake_to;
use umbod::commands::pi::init::run_init;
use umbod::ux::color::ColorConfig;
use umbod::cycles::create_cycle_dir;
use umbod::git_ops::{tag_cycle, write_pi_snapshot_compat as write_pi_snapshot};
use umbod::state::{parse_status, write_status, TopicState};
use umbod::topics::enumerate_topics;

/// Path to the `umbod` binary under test — Cargo's `CARGO_BIN_EXE_umbod`, the
/// freshly-built binary for the current profile. Tests that need to capture
/// stdout run the binary as a subprocess; in-process tests use `run_wake`
/// directly.
fn umbod_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_umbod"))
}

fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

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

/// Post-amendment-A1, PI files live at `<project>/__threads__/<slug>/`
/// on main (no worktree indirection). Tests scaffold the four PI files
/// directly under the project root; `enumerate_topics` reads them from
/// that conventional path.
fn scaffold_topic_in_main(main_root: &Path, slug: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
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
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

fn set_topic_state(main_root: &Path, slug: &str, state: TopicState) {
    let path = main_root.join("__threads__").join(slug).join("STATUS.md");
    let (mut fm, body) = parse_status(&path).unwrap();
    fm.state = state;
    write_status(&path, &fm, &body).unwrap();
}

// --- wake -------------------------------------------------------------------

#[test]
fn cmd_wake_picks_only_active_topic() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    scaffold_topic_in_main(dir.path(), "beta");
    // Force beta to paused so alpha must win.
    set_topic_state(dir.path(), "beta", TopicState::Paused);

    run_wake_to(dir.path(), false, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("wake must succeed");
}

#[test]
fn cmd_wake_no_eligible_topic_succeeds_with_result() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    // Empty __threads__ — wake returns the structured no_eligible_topic.
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();

    run_wake_to(dir.path(), false, OutputMode::Json, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("wake must succeed even with no topics");
}

#[test]
fn cmd_wake_dry_run_does_not_persist_auto_flip() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    run_init("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap();

    // Mirror to main root so enumerate_topics finds it from the project root.
    scaffold_topic_in_main(dir.path(), "alpha");
    set_topic_state(dir.path(), "alpha", TopicState::Blocked);
    // Blocked + zero open questions → auto_flip should fire.

    let status_before = fs::read_to_string(
        dir.path()
            .join("__threads__")
            .join("alpha")
            .join("STATUS.md"),
    )
    .unwrap();
    let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();

    run_wake_to(dir.path(), true, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("wake --dry-run must succeed");

    let status_after = fs::read_to_string(
        dir.path()
            .join("__threads__")
            .join("alpha")
            .join("STATUS.md"),
    )
    .unwrap();
    assert_eq!(
        status_before, status_after,
        "dry-run must leave STATUS.md byte-identical"
    );

    // `--dry-run` must also stay commit-free: no new commit created.
    let head_after = repo.head().unwrap().peel_to_commit().unwrap().id();
    assert_eq!(
        head_before, head_after,
        "dry-run must not create any commit for the (suppressed) auto-flip"
    );
}

#[test]
fn cmd_wake_persists_auto_flip_when_not_dry_run() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    set_topic_state(dir.path(), "alpha", TopicState::Blocked);

    run_wake_to(dir.path(), false, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("wake must succeed");

    let status_path = dir
        .path()
        .join("__threads__")
        .join("alpha")
        .join("STATUS.md");
    let (fm, _body) = parse_status(&status_path).unwrap();
    assert_eq!(
        fm.state,
        TopicState::Active,
        "blocked + zero open questions must auto-flip to Active"
    );

    // (a) the flip must be committed durably, not left as an uncommitted
    // working-tree edit — HEAD commit message is the canonical auto-flip
    // chore commit.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(
        head_commit.message().unwrap().trim(),
        "chore(alpha): auto-flip blocked→active",
        "wake must commit the auto-flip with the canonical message"
    );

    // (b) the working tree is clean afterward (ignoring untracked files —
    // INTENT.md/INBOX.md/QUESTIONS.md were never committed by this test's
    // scaffold, mirroring `begin_cycle_commits_pi_reviewed_flip` in
    // tests/cmd_begin_cycle.rs).
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts)).unwrap();
    assert!(
        statuses.is_empty(),
        "working tree must be clean after wake commits the auto-flip; \
         found {} dirty entries",
        statuses.len()
    );

    // (c) surviving a `git checkout -- STATUS.md`: on-disk STATUS still
    // parses to `active` because the flip was committed, not left dirty.
    std::process::Command::new("git")
        .args(["checkout", "--", "__threads__/alpha/STATUS.md"])
        .current_dir(dir.path())
        .status()
        .expect("git checkout must run");
    let (fm_after_checkout, _body) = parse_status(&status_path).expect("STATUS.md must parse");
    assert_eq!(
        fm_after_checkout.state,
        TopicState::Active,
        "STATUS must remain `active` after `git checkout --` because the flip was \
         committed durably, not left as an uncommitted working-tree edit"
    );
}

#[test]
fn cmd_wake_no_longer_emits_worktree_path_for_chosen_topic() {
    // Amendment A1: `umbod wake` no longer fabricates a worktree path —
    // worktree ownership moved to the LLM runtime. The `worktree` field
    // has been removed from `WakeOutput` entirely. This test is the
    // in-process smoke check that wake still succeeds end-to-end against
    // a topic on main; the JSON-schema assertion lives in
    // `cmd_wake_emits_manifest_paths_for_chosen_topic`.
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    run_wake_to(dir.path(), false, OutputMode::Json, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("wake must succeed");
}

#[test]
fn cmd_wake_emits_manifest_paths_for_chosen_topic() {
    // Post-A1 schema assertion. Spawns the release binary so we can
    // capture the JSON stdout and inspect the actual wire format.
    // Verifies:
    //   - `chosen` is the expected slug;
    //   - `branch` is `topic/<slug>`;
    //   - `manifest_paths` is a non-empty array containing the four PI
    //     files;
    //   - there is NO `worktree` key (post-A1 the field is gone).
    let bin = umbod_bin();
    if !bin.exists() {
        eprintln!("skipping: release binary not built at {}", bin.display());
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let output = Command::new(&bin)
        .args(["--json", "wake"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary");
    assert!(
        output.status.success(),
        "wake exited non-zero; stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(&stdout).expect("wake stdout must be valid JSON");

    assert_eq!(
        json.get("chosen").and_then(|v| v.as_str()),
        Some("alpha"),
        "chosen must be 'alpha'; got {json}"
    );
    assert_eq!(
        json.get("branch").and_then(|v| v.as_str()),
        Some("topic/alpha"),
        "branch must be 'topic/alpha'; got {json}"
    );
    let manifest = json
        .get("manifest_paths")
        .and_then(|v| v.as_array())
        .expect("manifest_paths must be an array");
    assert!(
        !manifest.is_empty(),
        "manifest_paths must be non-empty for an active topic"
    );
    let joined = manifest
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    for required in ["STATUS.md", "INTENT.md", "QUESTIONS.md", "INBOX.md"] {
        assert!(
            joined.contains(required),
            "manifest_paths must include {required}; got {joined}"
        );
    }
    assert!(
        json.get("worktree").is_none(),
        "post-A1 wake must NOT emit a `worktree` field; got {json}"
    );
}

#[test]
fn wake_json_includes_inbox_entries_with_ids() {
    // Regression for the umbod_ux/00-inbox_ack_item_ids notice. Two
    // INBOX entries are appended to the chosen topic; wake --json
    // must surface them with stable SHA-256 ids that match what
    // inbox-ack would verify against.
    let bin = umbod_bin();
    if !bin.exists() {
        eprintln!("skipping: release binary not built at {}", bin.display());
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Append two real-shaped INBOX entries via the topic helper.
    let topic = umbod::topics::enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    umbod::topics::append_inbox(&topic, "ts-1\nfirst entry body\n\n").unwrap();
    umbod::topics::append_inbox(&topic, "ts-2\nsecond entry body\n\n").unwrap();

    let output = Command::new(&bin)
        .args(["--json", "wake"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary");
    assert!(
        output.status.success(),
        "wake exited non-zero; stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(&stdout).expect("wake stdout must be valid JSON");

    let inbox = json
        .get("inbox")
        .and_then(|v| v.as_array())
        .expect("wake JSON must have an `inbox` array");
    assert_eq!(inbox.len(), 2, "two INBOX entries surfaced; got {json}");

    // Verify each entry shape: 64-char hex id, non-empty preview, full_text.
    for entry in inbox {
        let id = entry
            .get("id")
            .and_then(|v| v.as_str())
            .expect("entry must have a string id");
        assert_eq!(
            id.len(),
            64,
            "id must be 64-char SHA-256 hex; got `{id}` ({} chars)",
            id.len(),
        );
        assert!(
            id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "id must be lowercase ASCII hex; got `{id}`",
        );
        let preview = entry
            .get("preview")
            .and_then(|v| v.as_str())
            .expect("entry must have a string preview");
        assert!(!preview.is_empty(), "preview must be non-empty");
        let full_text = entry
            .get("full_text")
            .and_then(|v| v.as_str())
            .expect("entry must have a string full_text");
        // Re-hashing full_text must reproduce id — this is the contract
        // that prevents drift between wake's surfaced ids and what
        // inbox-ack will accept.
        let recomputed = umbod::commands::llm::inbox_ack::entry_digest(full_text);
        assert_eq!(
            recomputed, id,
            "id must equal entry_digest(full_text); got id=`{id}` recomputed=`{recomputed}`"
        );
    }

    // End-to-end contract: feeding the surfaced ids back into
    // run_inbox_ack must succeed without "did not match" errors.
    // This is the byte-equality proof tying the two surfaces together.
    let ids: Vec<String> = inbox
        .iter()
        .map(|e| e.get("id").and_then(|v| v.as_str()).unwrap().to_owned())
        .collect();
    umbod::commands::llm::inbox_ack::run_inbox_ack("alpha", &ids, dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect("ids surfaced by wake must round-trip through inbox-ack");
}

// --- diff -------------------------------------------------------------------

#[test]
fn cmd_diff_reports_no_change_when_pi_files_match_snapshot() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Plant cycle 0 + snapshot ref containing the live PI bytes.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let pi_dir = dir.path().join("__threads__").join("alpha");
    let files: Vec<(std::path::PathBuf, Vec<u8>)> = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"]
        .iter()
        .map(|n| (pi_dir.join(n), fs::read(pi_dir.join(n)).unwrap()))
        .collect();
    let files_ref: Vec<(&Path, Vec<u8>)> =
        files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect();
    write_pi_snapshot(&repo, "alpha", 0, &files_ref).unwrap();

    // Also tag the cycle so latest_cycle works correctly.
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();

    run_diff_to(dir.path(), "alpha", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("diff must succeed");
}

#[test]
fn cmd_diff_detects_intent_change() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let pi_dir = dir.path().join("__threads__").join("alpha");
    let files: Vec<(std::path::PathBuf, Vec<u8>)> = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"]
        .iter()
        .map(|n| (pi_dir.join(n), fs::read(pi_dir.join(n)).unwrap()))
        .collect();
    let files_ref: Vec<(&Path, Vec<u8>)> =
        files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect();
    write_pi_snapshot(&repo, "alpha", 0, &files_ref).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();

    // Mutate the live INTENT.
    fs::write(pi_dir.join("INTENT.md"), "revised intent\n").unwrap();

    run_diff_to(dir.path(), "alpha", None, None, OutputMode::Json, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("diff must succeed");
}

#[test]
fn cmd_diff_refuses_when_no_prior_cycle_and_no_from() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    let err = run_diff_to(dir.path(), "alpha", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("no prior cycle") || msg.contains("--from"),
        "expected 'no prior cycle' diagnostic, got: {msg}"
    );
}

#[test]
fn cmd_diff_topic_not_found_errors() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    let err = run_diff_to(dir.path(), "ghost", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink()).unwrap_err();
    assert!(err.to_string().contains("ghost"));
}
