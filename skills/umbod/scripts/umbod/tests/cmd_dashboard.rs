//! Integration tests for `umbod status` and `umbod show` (Step 1 of
//! cmd-pi-read).
//!
//! Each test arranges a temp project with one or more synthetic topics
//! laid out under `__threads__/` (a real git repo is only needed for
//! the recent-commits column and the orphan-cycle advisory tests below;
//! the handlers degrade gracefully when no repo is discoverable
//! otherwise). Tests assert on the textual / JSON shape of the rendered
//! output via the writer-aware `_to` entry points.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::show::run_show_to;
use umbod::commands::pi::status::run_status_to;
use umbod::cycles::{create_cycle_dir, cycle_dir_path, write_cycle_files, FinishCycleArgs, Outcome};
use umbod::state::{write_stall_counter, Priority, StatusFrontmatter, TopicState};
use umbod::topics::enumerate_topics;
use umbod::ux::color::{detect_for_writer, ColorConfig};
use umbod::ux::error::UmbodError;
use umbod::ux::render::doc::RETIRED_GLYPHS;

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/` with the
/// four PI files and the supplied frontmatter.
/// NOT moved to `tests/common`: seed content differs from the other
/// `make_topic` copies (own `INTENT.md`/`STATUS.md` body text, and no
/// `cycles/cycle-001/` dir) -- a real divergence, not cosmetic -- so the
/// family as a whole stays put. See `cmd_ack.rs`'s copy for the one
/// pair that IS byte-identical.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    let body = format!("{slug}: synthetic test topic.\n");
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{body}"),
    )
    .unwrap();
    fs::write(
        topic_dir.join("INTENT.md"),
        format!("# Brief for {slug}\n\nTest brief body.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

/// Stamp a HANDOFF.md into a synthetic cycle directory so `umbod status`
/// can surface the last-cycle outcome column.
fn make_cycle_handoff(root: &Path, slug: &str, cycle: u32, outcome: &str, next_decision: &str) {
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
         # Cycle {cycle:03} HANDOFF\n\n\
         Outcome: **{outcome}**\n\n\
         Next decision: {next_decision}\n",
    );
    fs::write(dir.join("HANDOFF.md"), handoff).unwrap();
    fs::write(
        dir.join("WORKLOG.md"),
        format!("Worklog body for cycle {cycle:03}.\n"),
    )
    .unwrap();
    fs::write(
        dir.join("ARTIFACTS.md"),
        format!("# Cycle {cycle:03} ARTIFACTS\n\n## Artifacts\n\n(none)\n"),
    )
    .unwrap();
}

fn run_status_to_string(
    root: &Path,
    detailed: bool,
    json: bool,
    _no_color: bool,
) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_status_to(root, detailed, mode, &color, &mut buf).expect("status must succeed");
    String::from_utf8(buf).expect("status output must be utf-8")
}

/// Init a bare git repo at `dir` with a usable `user.*` config, for
/// tests that need `detect_orphan_cycle` (via a discoverable repo) to
/// see real cycle tags (or their absence).
fn init_repo(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    let mut cfg = repo.config().expect("config");
    cfg.set_str("user.name", "umbod-test").unwrap();
    cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    repo
}

/// Write a finalized (HANDOFF/WORKLOG/ARTIFACTS) cycle dir for `slug`
/// at cycle `n`, without stamping the `cycle/<slug>/<n>` tag — this is
/// exactly the on-disk shape `detect_orphan_cycle` flags as an orphan.
fn finalize_cycle_without_tag(root: &Path, slug: &str, n: u32) {
    let topic = enumerate_topics(root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .expect("topic enumerable");
    create_cycle_dir(&topic, n).unwrap();
    // `write_cycle_files` seals whatever is already at
    // `<cycle_dir>/WORKLOG.md` in place; seed it before finalizing.
    fs::write(cycle_dir_path(&topic, n).join("WORKLOG.md"), "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    let args = FinishCycleArgs {
        next_decision: "decide",
        artifacts: &empty,
        roadmap_refs: &empty,
        outcome: Outcome::Open,
    };
    write_cycle_files(&topic, n, args).unwrap();
}

fn run_show_to_string(root: &Path, slug: &str, json: bool) -> String {
    let mode = if json { OutputMode::Json } else { OutputMode::Human };
    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_show_to(root, slug, mode, &color, &mut buf).expect("show must succeed");
    String::from_utf8(buf).expect("show output must be utf-8")
}

#[test]
fn cmd_status_human_lists_each_topic_with_state_column() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));
    make_topic(dir.path(), "beta", &{
        let mut fm = common::default_status("beta", TopicState::Paused);
        fm.priority = Priority::High;
        fm
    });

    let buf = run_status_to_string(dir.path(), false, false, true);
    // Header is printed.
    assert!(buf.contains("topic"));
    assert!(buf.contains("state"));
    assert!(buf.contains("priority"));
    assert!(buf.contains("open-Qs"));
    assert!(buf.contains("stall"));
    // Both slugs appear.
    assert!(buf.contains("alpha"), "alpha row missing: {buf}");
    assert!(buf.contains("beta"), "beta row missing: {buf}");
    // States surface.
    assert!(buf.contains("active"));
    assert!(buf.contains("paused"));
    // Priority column reflects the override.
    assert!(buf.contains("high"));
}

#[test]
fn cmd_status_json_emits_array_of_objects() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "gamma", &common::default_status("gamma", TopicState::Active));

    let raw = run_status_to_string(dir.path(), false, true, true);
    let parsed: Value = serde_json::from_str(&raw).expect("status --json must be valid JSON");
    let arr = parsed.as_array().expect("top-level array");
    assert_eq!(arr.len(), 1);
    let row = &arr[0];
    assert_eq!(row["topic"], "gamma");
    assert_eq!(row["state"], "active");
    assert_eq!(row["priority"], "normal");
    assert_eq!(row["open_questions"], 0);
    assert_eq!(row["escalated"], false);
}

#[test]
fn cmd_status_json_includes_last_cycle_outcome_when_handoff_present() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "delta", &common::default_status("delta", TopicState::NeedsPiReview));
    make_cycle_handoff(dir.path(), "delta", 1, "open", "explore the disulfide pattern");

    let raw = run_status_to_string(dir.path(), false, true, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["last_outcome"], "open");
}

#[test]
fn cmd_status_marks_stall_warn_at_threshold_minus_one() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "stalling",
        &common::default_status("stalling", TopicState::Active),
    );
    let topic_root = dir.path().join("__threads__").join("stalling");
    write_stall_counter(&topic_root, 2).unwrap();

    let buf = run_status_to_string(dir.path(), false, false, true);
    assert!(buf.contains("2/3"));
    assert!(
        buf.contains("near-stall"),
        "expected near-stall marker at counter=threshold-1; got: {buf}",
    );
}

#[test]
fn cmd_status_marks_stalled_red_at_threshold() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "really-stuck",
        &common::default_status("really-stuck", TopicState::Stalled),
    );
    let topic_root = dir.path().join("__threads__").join("really-stuck");
    write_stall_counter(&topic_root, 3).unwrap();

    let raw = run_status_to_string(dir.path(), false, true, true);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let row = &parsed.as_array().unwrap()[0];
    assert_eq!(row["state"], "stalled");
    assert_eq!(row["stall_counter"], 3);
    assert_eq!(row["stall_threshold"], 3);
}

#[test]
fn cmd_status_detailed_dumps_frontmatter() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "epsilon", &common::default_status("epsilon", TopicState::Active));
    let buf = run_status_to_string(dir.path(), true, false, true);
    assert!(
        buf.contains("review_cadence"),
        "detailed mode must include frontmatter dump: {buf}"
    );
}

#[test]
fn cmd_show_human_renders_all_sections() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "story",
        &common::default_status("story", TopicState::Active),
    );
    make_cycle_handoff(
        dir.path(),
        "story",
        1,
        "blocked-on-questions",
        "answer Q-001 about loading order",
    );
    // Add an open question.
    fs::write(
        dir.path().join("__threads__").join("story").join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 What is the expected loading order?\n*answer:*\n\n",
    )
    .unwrap();

    let buf = run_show_to_string(dir.path(), "story", false);
    // Canon-styled human output: document title is the topic slug.
    assert!(buf.contains("story"), "topic slug must appear in output: {buf}");
    // Status section with key-value frontmatter.
    assert!(buf.contains("Status"), "Status section must appear: {buf}");
    assert!(buf.contains("state:"), "state KV must appear: {buf}");
    // Intent and cycle sections.
    assert!(buf.contains("Intent"), "Intent section must appear: {buf}");
    assert!(buf.contains("Latest cycle"), "Latest cycle section must appear: {buf}");
    // HANDOFF and WORKLOG bodies are rendered via Markdown block.
    assert!(buf.contains("HANDOFF.md"), "HANDOFF heading must appear: {buf}");
    assert!(buf.contains("WORKLOG.md"), "WORKLOG heading must appear: {buf}");
    // Open questions section.
    assert!(buf.contains("Open questions"), "Open questions section must appear: {buf}");
    assert!(buf.contains("Q-001"), "open question id must appear: {buf}");
    // No retired glyphs.
    for &g in RETIRED_GLYPHS {
        assert!(!buf.contains(g), "retired glyph `{g}` must not appear: {buf}");
    }
}

#[test]
fn cmd_show_json_shape_is_stable() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "json-topic",
        &common::default_status("json-topic", TopicState::Active),
    );
    let raw = run_show_to_string(dir.path(), "json-topic", true);
    let parsed: Value = serde_json::from_str(&raw).expect("show --json must be valid JSON");
    assert_eq!(parsed["topic"], "json-topic");
    assert!(parsed["frontmatter"].is_object());
    assert!(parsed["intent"].is_string());
    assert!(parsed["questions"].is_array());
    assert!(parsed["recent_commits"].is_array());
}

#[test]
fn cmd_show_errors_on_unknown_topic() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "exists", &common::default_status("exists", TopicState::Active));
    let mut buf: Vec<u8> = Vec::new();
    let err = run_show_to(dir.path(), "nope", OutputMode::Human, &ColorConfig::disabled(), &mut buf).unwrap_err();
    assert!(err.to_string().contains("not found"));
    // `show`'s topic lookup (inlined, then `shared::find_topic`) must
    // surface the documented E_NOTFOUND/4, not fall through to the
    // generic E_INTERNAL/15 fallback.
    common::expect_not_found(&err);
}

// ---------------------------------------------------------------------------
// pi_read_errors leaf: enumerate_topics failures on the read paths must
// map to their documented codes rather than falling through to the
// generic E_INTERNAL/15 fallback.
// ---------------------------------------------------------------------------

#[test]
fn cmd_status_threads_root_missing_maps_to_notfound() {
    let dir = tempdir().unwrap();
    // No `__threads__/` directory at all.
    let mut buf: Vec<u8> = Vec::new();
    let err = run_status_to(dir.path(), false, OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect_err("status must fail when __threads__/ is absent");
    common::expect_not_found(&err);
}

#[test]
fn cmd_show_threads_root_missing_maps_to_notfound() {
    let dir = tempdir().unwrap();
    // No `__threads__/` directory at all.
    let mut buf: Vec<u8> = Vec::new();
    let err = run_show_to(dir.path(), "anything", OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect_err("show must fail when __threads__/ is absent");
    common::expect_not_found(&err);
}

/// The silent one: a permission failure mid-`__threads__/`-walk must
/// surface as `E_IO`/6 through `umbod status`, not the generic
/// `E_INTERNAL`/15 fallback that today's bare `.with_context(...)?`
/// (resolving anyhow's blanket `From`) actually produces.
///
/// Self-verifying fixture: chmod 000 on `__threads__/` should block
/// `fs::read_dir`. If the platform or test runner bypasses Unix
/// permission bits (e.g. running as root in some CI containers), the
/// probe below detects that and skips rather than asserting a false
/// pass.
#[test]
fn cmd_status_permission_denied_walking_threads_maps_to_e_io() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "alpha", &common::default_status("alpha", TopicState::Active));

    let threads = dir.path().join("__threads__");
    fs::set_permissions(&threads, fs::Permissions::from_mode(0o000)).unwrap();
    let permission_bits_enforced = fs::read_dir(&threads).is_err();
    if !permission_bits_enforced {
        fs::set_permissions(&threads, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!(
            "skipping cmd_status_permission_denied_walking_threads_maps_to_e_io: \
             Unix permission bits are not enforced for this process (running as root?)"
        );
        return;
    }

    let mut buf: Vec<u8> = Vec::new();
    let result = run_status_to(dir.path(), false, OutputMode::Human, &ColorConfig::disabled(), &mut buf);
    // Restore permissions before any assertion can panic, so the tempdir
    // can still be cleaned up on drop.
    fs::set_permissions(&threads, fs::Permissions::from_mode(0o755)).unwrap();

    let err = result.expect_err("status must fail when __threads__/ cannot be read");
    let e = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"));
    assert!(
        matches!(e, UmbodError::IoError(_)),
        "expected UmbodError::IoError, got variant: {e:?}"
    );
    assert_eq!(e.exit_code(), 6, "E_IO must exit 6");
}

// ---------------------------------------------------------------------------
// Gap 2: no-retired-glyph assertion for status human output
// ---------------------------------------------------------------------------

#[test]
fn cmd_status_human_contains_no_retired_glyphs() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "glyph-check", &common::default_status("glyph-check", TopicState::Active));
    // Also set a near-stall counter so the stall word path is exercised.
    let topic_root = dir.path().join("__threads__").join("glyph-check");
    write_stall_counter(&topic_root, 2).unwrap();

    let mut buf: Vec<u8> = Vec::new();
    run_status_to(
        dir.path(),
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("status must succeed");
    let out = String::from_utf8(buf).expect("output must be utf-8");

    for &g in RETIRED_GLYPHS {
        assert!(
            !out.contains(g),
            "retired glyph `{g}` must not appear in status human output; got: {out:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Gap 1 colour test: near-stall word is painted yellow (SGR 33)
// ---------------------------------------------------------------------------

#[test]
fn cmd_status_near_stall_word_is_yellow_when_colour_enabled() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "stalling-color",
        &common::default_status("stalling-color", TopicState::Active),
    );
    let topic_root = dir.path().join("__threads__").join("stalling-color");
    // threshold=3, counter=2 → near-stall (counter+1 == threshold)
    write_stall_counter(&topic_root, 2).unwrap();

    // Force colour on (bypassing the isatty probe so the test env captures it).
    let color = detect_for_writer(false, true);
    let mut buf: Vec<u8> = Vec::new();
    run_status_to(dir.path(), false, OutputMode::Human, &color, &mut buf)
        .expect("status must succeed");
    let out = String::from_utf8(buf).expect("output must be utf-8");

    assert!(
        out.contains("near-stall"),
        "near-stall word must appear; got: {out:?}"
    );
    assert!(
        out.contains("\x1b[33m"),
        "near-stall word must be painted yellow (SGR 33); got: {out:?}"
    );
}

// ---------------------------------------------------------------------------
// Gap 3: --format llm assertion for status
// ---------------------------------------------------------------------------

#[test]
fn cmd_status_llm_is_nonempty_contains_slug_and_no_ansi() {
    let dir = tempdir().unwrap();
    make_topic(
        dir.path(),
        "llm-topic",
        &common::default_status("llm-topic", TopicState::Active),
    );

    let mut buf: Vec<u8> = Vec::new();
    run_status_to(
        dir.path(),
        false,
        OutputMode::Llm,
        &ColorConfig::disabled(),
        &mut buf,
    )
    .expect("status llm must succeed");
    let out = String::from_utf8(buf).expect("output must be utf-8");

    assert!(!out.is_empty(), "LLM status output must be non-empty");
    assert!(
        out.contains("llm-topic"),
        "LLM status output must contain the topic slug; got: {out:?}"
    );
    assert!(
        !out.contains('\x1b'),
        "LLM status output must not contain ANSI escapes; got: {out:?}"
    );
}

// ---------------------------------------------------------------------------
// Orphan-cycle advisory (re-homed from the retired `umbod wake`; see the
// `retire_wake_autoflip` roadmap leaf)
// ---------------------------------------------------------------------------

#[test]
fn cmd_status_surfaces_orphan_cycle_advisory() {
    let dir = tempdir().unwrap();
    let _repo = init_repo(dir.path());
    make_topic(dir.path(), "orphaned", &common::default_status("orphaned", TopicState::Active));
    // Finalize cycle-000 on disk but never stamp its `cycle/orphaned/0`
    // tag — exactly the crash-recovery shape `detect_orphan_cycle` flags.
    finalize_cycle_without_tag(dir.path(), "orphaned", 0);

    let buf = run_status_to_string(dir.path(), false, false, true);
    // No HEAD commit exists, so nothing is committed: the cycle is open.
    // STRENGTHENED: the advisory is the exact fact-only sentence and names
    // no flag or command.
    assert!(
        buf.contains("orphaned cycle-000 is open: no close commit and no tag cycle/orphaned/000"),
        "expected the fact-only open-cycle advisory; got: {buf}"
    );
    assert!(
        !buf.contains("--resume") && !buf.contains("--abort-prior") && !buf.contains("unsealed"),
        "advisory must not prescribe a flag; got: {buf}"
    );
}

#[test]
fn cmd_status_no_orphan_advisory_when_latest_cycle_is_tagged() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    make_topic(dir.path(), "clean", &common::default_status("clean", TopicState::Active));
    finalize_cycle_without_tag(dir.path(), "clean", 0);

    // Stamp the tag this time — no orphan.
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    umbod::git_ops::tag_cycle(&repo, "clean", 0, oid).unwrap();

    let buf = run_status_to_string(dir.path(), false, false, true);
    // STRENGTHENED: the old `!contains("unsealed cycle")` was vacuous once
    // the wording changed. A tagged cycle yields no cycle advisory at all.
    assert!(
        !buf.contains("clean cycle-000 is") && !buf.contains("is open") && !buf.contains("is absent"),
        "no cycle advisory expected once the cycle is tagged; got: {buf}"
    );
}

#[test]
fn cmd_show_malformed_status_is_schema_invalid() {
    // Pins `docs/cli.md`'s `2 (E_SCHEMA)` claim for `umbod show`, which the
    // v0.9.2 campaign added when the exhaustive `From<StatusError>` made that
    // code reachable. Before that conversion this path returned the generic
    // E_INTERNAL/15, so the exit code is the whole point of the assertion —
    // `expect_schema_invalid` checks the variant AND that it maps to 2.
    let dir = tempdir().unwrap();
    make_topic(dir.path(), "broken", &common::default_status("broken", TopicState::Active));
    // Replace the frontmatter with something that is not YAML at all.
    fs::write(
        dir.path().join("__threads__").join("broken").join("STATUS.md"),
        "---\nthis is: [not valid yaml\n---\nbody\n",
    )
    .unwrap();

    let mut buf: Vec<u8> = Vec::new();
    let err = run_show_to(dir.path(), "broken", OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .unwrap_err();
    common::expect_schema_invalid(&err);
}
