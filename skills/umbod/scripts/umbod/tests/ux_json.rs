//! Integration tests for `--json` output across read commands.
//!
//! Step 2 of the `cmd_ux_polish` leaf. For each read command we
//! exercise the writer-aware `run_X_to` entry point with `json = true`
//! and assert two things:
//!
//! 1. The captured byte buffer parses as valid JSON via
//!    [`serde_json::from_slice`].
//! 2. A few load-bearing fields are present and shaped per the
//!    cmd_ux_polish leaf spec (the leaf calls out `slug` / `state` /
//!    `priority` for status, `chosen` / `ranking` for next, and
//!    `violations` / `checks_run` for validate).
//!
//! The tests construct minimal topic fixtures inside `tempdir()` so
//! they do not touch a real git repository — every read handler we
//! cover here degrades gracefully when no repo is discoverable.

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::next::run_next_to;
use umbod::commands::pi::show::run_show_to;
use umbod::commands::pi::status::run_status_to;
use umbod::commands::pi::validate::run_validate_to_with_mode;
use umbod::commands::shared::log::run_log_to;
use umbod::commands::shared::questions::run_questions_to;
use umbod::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
use umbod::ux::color::ColorConfig;

/// Build the four PI files for a synthetic topic.
///
/// NOT a duplicate of the 8-copy `make_topic(root, slug, fm: &StatusFrontmatter)`
/// family elsewhere in the suite (`cmd_ack.rs` et al.) — this is a NAME
/// COLLISION: takes a `TopicState` directly rather than a full
/// `StatusFrontmatter`. Left as its own local fixture rather than
/// being folded into anything.
fn make_topic(root: &Path, slug: &str, state: TopicState) {
    let dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&dir).unwrap();
    let fm = StatusFrontmatter {
        topic: slug.to_owned(),
        state,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    };
    let yaml = serde_yaml::to_string(&fm).unwrap();
    fs::write(
        dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(
        dir.join("INTENT.md"),
        format!("# Brief for {slug}\n\n<PI fills this in>\n"),
    )
    .unwrap();
    fs::write(dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

/// Stamp a synthetic cycle dir so `log --cycle 1 --json` has something
/// to read.
fn make_cycle(root: &Path, slug: &str, cycle: u32) {
    let dir = root
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{cycle:03}"));
    fs::create_dir_all(&dir).unwrap();
    let handoff = format!(
        "---\n\
         cycle: {cycle}\n\
         topic: {slug}\n\
         artifacts: []\n\
         roadmap_refs: []\n\
         next_decision: \"continue\"\n\
         outcome: open\n\
         ---\n\
         # cycle-{cycle:03} HANDOFF\nNext: continue.\n",
    );
    fs::write(dir.join("HANDOFF.md"), handoff).unwrap();
    fs::write(dir.join("WORKLOG.md"), "stub worklog\n").unwrap();
    fs::write(
        dir.join("ARTIFACTS.md"),
        "# ARTIFACTS\n\n## Artifacts\n\n(none)\n",
    )
    .unwrap();
}

fn json_from_bytes(buf: &[u8]) -> Value {
    serde_json::from_slice(buf).expect("output must parse as JSON")
}

/// Initialise a fresh repo at `dir` with one initial commit so the
/// `validate` aggregator's `Repository::discover()` succeeds. Mirrors
/// the helper in `tests/cmd_validate.rs`.
fn init_repo(dir: &Path) {
    let repo = Repository::init(dir).expect("init repo");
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
}

#[test]
fn ux_json_status_emits_array_with_slug_state_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    run_status_to(dir.path(), false, OutputMode::Json, &ColorConfig::disabled(), &mut buf).expect("status succeeds");
    let v = json_from_bytes(&buf);
    let arr = v.as_array().expect("status JSON is an array");
    assert_eq!(arr.len(), 1);
    let row = &arr[0];
    assert_eq!(row["slug"], "alpha");
    assert_eq!(row["state"], "active");
    assert_eq!(row["priority"], "normal");
}

#[test]
fn ux_json_show_returns_object_for_known_topic() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "story", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "story", OutputMode::Json, &ColorConfig::disabled(), &mut buf).expect("show succeeds");
    let v = json_from_bytes(&buf);
    assert!(
        v.is_object(),
        "show --json should return a JSON object: {v}"
    );
    assert_eq!(v["topic"], "story");
}

#[test]
fn ux_json_asks_returns_array() {
    // `umbod asks` is retired; the digest path now lives in `umbod questions`
    // (bare invocation, no filter flags). Drive it the same way.
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(dir.path(), false, None, false, false, false, None, None, false, false, OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("questions digest succeeds");
    let v = json_from_bytes(&buf);
    assert!(
        v.is_array() || v.is_object(),
        "questions digest --json must be valid JSON (array or object): {v}"
    );
}

#[test]
fn ux_json_next_includes_chosen_and_ranking_under_explain() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    // explain = true triggers the full ranking trace
    run_next_to(dir.path(), true, OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("next succeeds");
    let v = json_from_bytes(&buf);
    assert!(
        v.get("chosen").is_some(),
        "next --json --explain must include `chosen`: {v}"
    );
    assert!(
        v.get("ranking").is_some() && v["ranking"].is_array(),
        "next --json --explain must include `ranking` array: {v}"
    );
}

#[test]
fn ux_json_validate_emits_violations_and_checks_run() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    let color = ColorConfig::disabled();
    let _exit = run_validate_to_with_mode(
        dir.path(),
        false,
        false,
        OutputMode::Json,
        &color,
        &mut buf,
    )
    .expect("validate succeeds (no I/O failure)");
    let v = json_from_bytes(&buf);
    assert!(
        v.is_object(),
        "validate --json must be a JSON object: {v}"
    );
    assert!(v["violations"].is_array());
    assert!(v["checks_run"].is_number());
}

#[test]
fn ux_json_log_index_emits_array_for_topic_with_no_cycles() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    run_log_to(dir.path(), "alpha", None, OutputMode::Json, &ColorConfig::disabled(), &mut buf).expect("log succeeds");
    let v = json_from_bytes(&buf);
    assert!(
        v.is_array() || v.is_object(),
        "log index --json must be valid JSON: {v}"
    );
}

#[test]
fn ux_json_log_cycle_returns_object_with_handoff_and_worklog() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    make_cycle(dir.path(), "alpha", 1);
    let mut buf: Vec<u8> = Vec::new();
    run_log_to(dir.path(), "alpha", Some(1), OutputMode::Json, &ColorConfig::disabled(), &mut buf).expect("log --cycle succeeds");
    let v = json_from_bytes(&buf);
    assert_eq!(v["topic"], "alpha");
    assert_eq!(v["cycle"], 1);
    assert!(v["handoff"].is_string(), "handoff must be a string: {v}");
    assert!(v["worklog"].is_string(), "worklog must be a string: {v}");
}

#[test]
fn ux_json_questions_emits_valid_json() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", TopicState::Active);
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(dir.path(), false, None, false, false, false, None, None, false, false, OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("questions succeeds");
    let v = json_from_bytes(&buf);
    assert!(
        v.is_array() || v.is_object(),
        "questions --json must parse as valid JSON: {v}"
    );
}
