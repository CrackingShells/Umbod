//! Integration tests for `umbod log` and `umbod search-reports`
//! (Step 4 of cmd-pi-read).

mod common;

use std::fs;
use std::path::Path;

use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::{OutputMode, ReportType};
use umbod::commands::pi::search_reports::run_search_reports_to;
use umbod::commands::shared::log::run_log_to;
use umbod::state::{StatusFrontmatter, TopicState};
use umbod::ux::color::ColorConfig;

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/`.
/// NOT moved to `tests/common`: seed content (`STATUS.md`/`INTENT.md`
/// body text) differs from the other `make_topic` copies -- a real
/// divergence, not cosmetic -- so the family as a whole stays put. See
/// `cmd_ack.rs`'s copy for the one pair that IS byte-identical.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), format!("brief for {slug}\n")).unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

fn make_handoff(
    root: &Path,
    slug: &str,
    cycle: u32,
    outcome: &str,
    next_decision: &str,
    body_summary: &str,
) {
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
         next_decision: {next_decision:?}\n\
         outcome: {outcome}\n\
         ---\n\
         {body_summary}\n",
    );
    fs::write(dir.join("HANDOFF.md"), handoff).unwrap();
    fs::write(
        dir.join("WORKLOG.md"),
        format!("WORKLOG body for cycle {cycle:03}\n"),
    )
    .unwrap();
    fs::write(dir.join("ARTIFACTS.md"), "art\n").unwrap();
}

fn run_log_str(root: &Path, slug: &str, cycle: Option<u32>, json: bool) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_log_to(root, slug, cycle, mode, &color, &mut buf).expect("log must succeed");
    String::from_utf8(buf).unwrap()
}

fn run_search_str(
    root: &Path,
    query: &str,
    topic: Option<&str>,
    rtype: Option<ReportType>,
    json: bool,
) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_search_reports_to(root, query, topic, rtype, mode, &color, &mut buf)
        .expect("search must succeed");
    String::from_utf8(buf).unwrap()
}

// ---------------------------------------------------------------------------
// log
// ---------------------------------------------------------------------------

#[test]
fn cmd_log_index_lists_all_cycles_with_summaries() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    make_handoff(dir.path(), "alpha", 1, "open", "decide-next", "first cycle summary line");
    make_handoff(dir.path(), "alpha", 2, "proposed-resolution", "review", "second cycle summary line");

    let out = run_log_str(dir.path(), "alpha", None, false);
    assert!(out.contains("cycle index"));
    assert!(out.contains("cycle-001"));
    assert!(out.contains("cycle-002"));
    assert!(out.contains("first cycle summary line"));
    assert!(out.contains("second cycle summary line"));
    // Outcome label visible.
    assert!(out.contains("open"));
    assert!(out.contains("proposed-resolution"));
}

#[test]
fn cmd_log_specific_cycle_renders_handoff_and_worklog() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "beta", &common::default_status("beta", TopicState::Active));
    make_handoff(dir.path(), "beta", 7, "open", "do-thing", "cycle 7 body line");

    let out = run_log_str(dir.path(), "beta", Some(7), false);
    assert!(out.contains("cycle-007"));
    assert!(out.contains("HANDOFF.md"));
    assert!(out.contains("WORKLOG.md"));
    assert!(out.contains("WORKLOG body for cycle 007"));
    assert!(out.contains("cycle 7 body line"));
}

#[test]
fn cmd_log_unknown_cycle_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "gamma", &common::default_status("gamma", TopicState::Active));
    make_handoff(dir.path(), "gamma", 1, "open", "x", "ok");

    let mut buf: Vec<u8> = Vec::new();
    let err = run_log_to(
        dir.path(),
        "gamma",
        Some(99),
        OutputMode::Human,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .unwrap_err();
    // v0.9.2 shared_read_errors leaf: cycle-not-found used to be a bare
    // `anyhow!(...)`, falling through to E_INTERNAL/15 instead of the
    // documented E_NOTFOUND/4.
    common::expect_not_found(&err);
    assert!(err.to_string().contains("not found"));
}

/// v0.9.2 shared_read_errors leaf: `enumerate_topics` used to be
/// discarded behind a bare `.with_context(...)?`, so a missing
/// `__threads__/` fell through to E_INTERNAL/15 instead of E_NOTFOUND/4.
#[test]
fn cmd_log_enumerate_topics_missing_threads_dir_is_not_found() {
    let dir = tempdir().unwrap();
    // No `__threads__/` at all.
    let mut buf: Vec<u8> = Vec::new();
    let err = run_log_to(
        dir.path(),
        "ghost",
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect_err("missing __threads__ must error");
    common::expect_not_found(&err);
}

/// v0.9.2 shared_read_errors leaf: the private topic lookup used a
/// bare `anyhow!(...)` for an unknown slug, falling through to
/// E_INTERNAL/15 instead of E_NOTFOUND/4.
#[test]
fn cmd_log_unknown_topic_is_not_found() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    let mut buf: Vec<u8> = Vec::new();
    let err = run_log_to(
        dir.path(),
        "ghost",
        None,
        OutputMode::Human,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect_err("unknown topic must error");
    common::expect_not_found(&err);
    assert!(err.to_string().contains("ghost"), "expected slug in error");
}

#[test]
fn cmd_log_json_index_is_well_formed() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "json-log", &common::default_status("json-log", TopicState::Active));
    make_handoff(dir.path(), "json-log", 1, "open", "next-decision", "body summary");

    let raw = run_log_str(dir.path(), "json-log", None, true);
    let parsed: Value = serde_json::from_str(&raw).expect("log --json must parse");
    assert_eq!(parsed["topic"], "json-log");
    let cycles = parsed["cycles"].as_array().unwrap();
    assert_eq!(cycles.len(), 1);
    assert_eq!(cycles[0]["cycle"], 1);
    assert_eq!(cycles[0]["frontmatter"]["outcome"], "open");
    assert_eq!(cycles[0]["frontmatter"]["next_decision"], "next-decision");
}

#[test]
fn cmd_log_json_specific_cycle_shape() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "j2", &common::default_status("j2", TopicState::Active));
    make_handoff(dir.path(), "j2", 3, "blocked-on-questions", "ask", "body");

    let raw = run_log_str(dir.path(), "j2", Some(3), true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["topic"], "j2");
    assert_eq!(parsed["cycle"], 3);
    assert!(parsed["handoff"].is_string());
    assert!(parsed["worklog"].is_string());
    assert_eq!(parsed["frontmatter"]["outcome"], "blocked-on-questions");
}

// ---------------------------------------------------------------------------
// search-reports
// ---------------------------------------------------------------------------

fn make_report(root: &Path, topic: &str, file_name: &str, body: &str) {
    let dir = root.join("__reports__").join(topic);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file_name), body).unwrap();
}

#[test]
fn cmd_search_reports_returns_path_and_matching_lines() {
    let dir = tempdir().unwrap();
    make_report(
        dir.path(),
        "alpha",
        "01-analysis-baseline_v1.md",
        "# Analysis\n\nDisulfide bond pattern looks canonical.\nNo other findings.\n",
    );
    let raw = run_search_str(dir.path(), "Disulfide", None, None, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert!(arr[0]["path"].as_str().unwrap().ends_with("01-analysis-baseline_v1.md"));
    assert_eq!(arr[0]["topic"], "alpha");
    let matches = arr[0]["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0]["line"], 3);
    assert!(matches[0]["text"].as_str().unwrap().contains("Disulfide"));
}

#[test]
fn cmd_search_reports_filters_by_topic() {
    let dir = tempdir().unwrap();
    make_report(
        dir.path(),
        "alpha",
        "01-analysis-target_v1.md",
        "Important keyword here\n",
    );
    make_report(
        dir.path(),
        "beta",
        "01-analysis-other_v1.md",
        "Important keyword here\n",
    );

    let raw = run_search_str(dir.path(), "Important", Some("alpha"), None, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["topic"], "alpha");
}

#[test]
fn cmd_search_reports_filters_by_type_prefix() {
    let dir = tempdir().unwrap();
    make_report(
        dir.path(),
        "alpha",
        "01-analysis-arch_v1.md",
        "shared keyword foo\n",
    );
    make_report(
        dir.path(),
        "alpha",
        "02-knowledge-handoff_v1.md",
        "shared keyword foo\n",
    );

    let raw = run_search_str(dir.path(), "keyword", None, Some(ReportType::Analysis), true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert!(arr[0]["name_segment"]
        .as_str()
        .unwrap()
        .starts_with("analysis"));
}

#[test]
fn cmd_search_reports_human_mode_renders_paths() {
    let dir = tempdir().unwrap();
    make_report(
        dir.path(),
        "alpha",
        "01-test-suite_v1.md",
        "test plan: failure scenarios\n",
    );

    let buf = run_search_str(dir.path(), "failure", None, None, false);
    assert!(buf.contains("01-test-suite_v1.md"));
    assert!(buf.contains("topic=alpha"));
    assert!(buf.contains("test plan: failure scenarios"));
}

#[test]
fn cmd_search_reports_no_matches_human_mode_says_so() {
    let dir = tempdir().unwrap();
    make_report(
        dir.path(),
        "alpha",
        "01-analysis-baseline_v1.md",
        "irrelevant content\n",
    );
    let buf = run_search_str(dir.path(), "needle-not-in-haystack", None, None, false);
    assert!(buf.contains("no matches"));
}

#[test]
fn cmd_search_reports_handles_missing_reports_dir() {
    let dir = tempdir().unwrap();
    // No __reports__/ directory at all.
    let raw = run_search_str(dir.path(), "anything", None, None, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 0);
}
