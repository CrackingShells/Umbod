//! Integration tests for the asks-compatible digest path of `umbod questions`
//! and for `umbod next [--explain]`.
//!
//! The three former `asks` tests now drive `run_questions_to` in no-filter
//! (digest) mode — the identical render path that replaced `umbod asks` in the
//! Step 1 consolidation. The four `next` tests are unchanged.

mod common;

use std::fs;
use std::path::Path;

use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::next::run_next_to;
use umbod::commands::shared::questions::run_questions_to;
use umbod::state::{Priority, StatusFrontmatter, TopicState};
use umbod::ux::color::ColorConfig;

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/`.
/// NOT moved to `tests/common`: `STATUS.md`/`INTENT.md` seed content
/// differs from the other `make_topic` copies -- a real divergence, not
/// cosmetic -- so the family as a whole stays put. See `cmd_ack.rs`'s
/// copy for the one pair that IS byte-identical.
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
         body\n",
    );
    fs::write(dir.join("HANDOFF.md"), handoff).unwrap();
    fs::write(dir.join("WORKLOG.md"), "wlog\n").unwrap();
    fs::write(dir.join("ARTIFACTS.md"), "art\n").unwrap();
}

/// Drive the digest path: no filters set → digest mode.
fn run_digest_str(root: &Path, json: bool) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let mut buf: Vec<u8> = Vec::new();
    run_questions_to(
        root,
        false,
        None,
        false,
        false,
        false,
        None,
        None,
        false,
        false,
        mode,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("questions digest must succeed");
    String::from_utf8(buf).unwrap()
}

fn run_next_str(root: &Path, explain: bool, json: bool) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let mut buf: Vec<u8> = Vec::new();
    run_next_to(root, explain, mode, &ColorConfig::disabled(), &mut buf)
        .expect("next must succeed");
    String::from_utf8(buf).unwrap()
}

// ---------------------------------------------------------------------------
// Former `umbod asks` tests — now drive the digest path of `umbod questions`
// ---------------------------------------------------------------------------

#[test]
fn cmd_asks_aggregates_open_questions_and_next_decision() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    fs::write(
        dir.path().join("__threads__").join("alpha").join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 What dataset?\n*answer:*\n\n",
    )
    .unwrap();
    make_handoff(dir.path(), "alpha", 1, "open", "answer Q-001 about dataset");

    let raw = run_digest_str(dir.path(), true);
    let parsed: Value = serde_json::from_str(&raw).expect("questions digest --json must parse");
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["topic"], "alpha");
    // Q-001 carries no explicit `*priority:*` line, so it parses as
    // `hard` (the legacy-question default) and is open: the persisted
    // `active` state must render as the *derived* `blocked` overlay
    // (see `derive_display_state` in `commands/shared/questions.rs`),
    // not the raw persisted state.
    assert_eq!(arr[0]["state"], "blocked");
    assert_eq!(arr[0]["next_decision"], "answer Q-001 about dataset");
    assert_eq!(arr[0]["latest_cycle"], 1);
    assert_eq!(arr[0]["open_questions"].as_array().unwrap().len(), 1);
    assert_eq!(arr[0]["open_questions"][0]["id"], "Q-001");
    assert!(arr[0]["stall_message"].is_null());
}

#[test]
fn cmd_asks_surfaces_stalled_reminder() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "stuck",
        &common::default_status("stuck", TopicState::Stalled),
    );

    let raw = run_digest_str(dir.path(), true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let row = &parsed.as_array().unwrap()[0];
    assert_eq!(row["state"], "stalled");
    let msg = row["stall_message"].as_str().unwrap();
    assert!(msg.contains("STALLED"));
    assert!(msg.contains("umbod resume stuck"));
}

#[test]
fn cmd_asks_human_lists_topic_headers() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    make_topic(dir.path(), "beta", &common::default_status("beta", TopicState::Blocked));

    let buf = run_digest_str(dir.path(), false);
    // Section title format: "{slug} [{state}]" — rendered as an h2 heading
    // (no leading `#` in human output; only LLM renderer adds `## ` prefix).
    assert!(buf.contains("alpha"), "alpha topic must appear: {buf}");
    assert!(buf.contains("beta"), "beta topic must appear: {buf}");
    assert!(buf.contains("[active]"), "[active] state must appear: {buf}");
    assert!(buf.contains("[blocked]"), "[blocked] state must appear: {buf}");
    // No retired glyphs.
    for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
        assert!(!buf.contains(g), "retired glyph `{g}` must not appear: {buf}");
    }
}

// ---------------------------------------------------------------------------
// next
// ---------------------------------------------------------------------------

#[test]
fn cmd_next_picks_high_priority_over_normal() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "low-prio", &common::default_status("low-prio", TopicState::Active));
    let mut high = common::default_status("urgent", TopicState::Active);
    high.priority = Priority::High;
    make_topic(dir.path(), "urgent", &high);

    let raw = run_next_str(dir.path(), false, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["winner"], "urgent");
}

#[test]
fn cmd_next_returns_null_winner_when_no_active_topics() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "paused", &common::default_status("paused", TopicState::Paused));
    make_topic(dir.path(), "stalled", &common::default_status("stalled", TopicState::Stalled));

    let raw = run_next_str(dir.path(), false, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert!(parsed["winner"].is_null());
}

#[test]
fn cmd_next_explain_mode_includes_trace() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    make_topic(dir.path(), "beta", &common::default_status("beta", TopicState::Paused));

    let raw = run_next_str(dir.path(), true, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["winner"], "alpha");
    let trace = parsed["trace"].as_array().expect("trace array");
    assert_eq!(trace.len(), 2);
    let beta = trace.iter().find(|t| t["topic"] == "beta").unwrap();
    assert_eq!(beta["state_before"], "paused");
    assert!(beta["excluded_reason"].as_str().unwrap().contains("paused"));
}

#[test]
fn cmd_next_does_not_mutate_state() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));

    // Snapshot STATUS bytes before...
    let status_path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let before = fs::read(&status_path).unwrap();
    let _ = run_next_str(dir.path(), true, false);
    let after = fs::read(&status_path).unwrap();
    assert_eq!(before, after, "umbod next must not mutate STATUS");
}

#[test]
fn cmd_next_explain_human_mode_renders_trace_section() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    let buf = run_next_str(dir.path(), true, false);
    assert!(buf.contains("ranking trace"));
    assert!(buf.contains("- alpha"));
    assert!(buf.contains("priority=normal"));
}

#[test]
fn cmd_next_llm_mode_is_terse_and_uncoloured() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));

    let mut buf: Vec<u8> = Vec::new();
    run_next_to(
        dir.path(),
        false,
        OutputMode::Llm,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("next --format llm must succeed");
    let output = String::from_utf8(buf).unwrap();

    // Must contain the winner slug.
    assert!(output.contains("alpha"), "llm output must contain winner: {output}");
    // Must not contain ANSI escape bytes.
    assert!(
        !output.contains('\x1b'),
        "llm output must not contain ANSI escapes: {output:?}",
    );
    // No retired glyphs.
    for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
        assert!(!output.contains(g), "retired glyph `{g}` must not appear: {output}");
    }
}
