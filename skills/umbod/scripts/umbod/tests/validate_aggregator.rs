//! Aggregator and reports tests for `umbod::validate`.
//!
//! Each test plants a synthetic project root in `tempdir()`, runs
//! [`validate_topic`] / [`validate_project`], and inspects the
//! aggregated [`ValidationReport`] structure.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::topics::{enumerate_topics, Topic};
use umbod::commands::pi::validate::ValidateNoFixView;
use umbod::ux::color::ColorConfig;
use umbod::ux::render::doc::RETIRED_GLYPHS;
use umbod::ux::render::human::HumanRenderer;
use umbod::ux::render::llm::LlmRenderer;
use umbod::validate::{validate_project, validate_topic, ViolationCode};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: byte-identical to the copies in
/// `validate_checks.rs` and `validate_fix.rs` (a 3-way match). `cycle_immutability.rs`/`handoff_io.rs`
/// differ only in `INTENT.md` seed text and `cycle_lifecycle.rs`
/// differs further still (delegates to a `write_status_md` helper) —
/// since the `scaffold_topic` family as a whole is not byte-identical,
/// and a second, unrelated `scaffold_topic(_, _, TopicState)` signature
/// also exists in `topics_io.rs`, the whole family stays put rather
/// than partially consolidating.
fn scaffold_topic(project_root: &Path, slug: &str) -> Topic {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug);
    fs::write(topic_dir.join("INTENT.md"), "intent body\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .expect("topic enumerable")
}

fn init_repo(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    repo
}

// --- validate_topic ---------------------------------------------------------

#[test]
fn validate_aggregator_topic_clean_when_all_files_valid() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    let report = validate_topic(&topic, &repo, dir.path());
    assert_eq!(report.topic, "alpha");
    assert!(report.is_clean(), "report not clean: {report:?}");
    assert_eq!(report.checks_run, 8);
    assert!(report.violations.is_empty());
}

#[test]
fn validate_aggregator_topic_collects_multiple_violations() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());

    // Break two things at once: empty INTENT, malformed QUESTIONS.
    fs::write(&topic.intent_path, "").unwrap();
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 Why?\nno answer line\n",
    )
    .unwrap();

    let report = validate_topic(&topic, &repo, dir.path());
    assert!(!report.is_clean());
    assert_eq!(report.checks_run, 8);
    let codes: Vec<ViolationCode> = report.violations.iter().map(|v| v.code).collect();
    assert!(codes.contains(&ViolationCode::IntentMissing));
    assert!(codes.contains(&ViolationCode::QuestionsMalformed));
}

#[test]
fn validate_aggregator_topic_runs_all_checks_even_when_clean() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    let report = validate_topic(&topic, &repo, dir.path());
    // Every primitive contributed exactly one increment, regardless
    // of pass/fail outcome.
    assert_eq!(report.checks_run, 8);
}

// --- validate_project -------------------------------------------------------

#[test]
fn validate_aggregator_project_returns_one_report_per_topic() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    scaffold_topic(dir.path(), "beta");

    let reports = validate_project(dir.path()).unwrap();
    assert_eq!(reports.len(), 2);
    let topics: Vec<&str> = reports.iter().map(|r| r.topic.as_str()).collect();
    assert!(topics.contains(&"alpha"));
    assert!(topics.contains(&"beta"));
}

#[test]
fn validate_aggregator_project_lenient_walk_for_broken_status() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    // Plant a broken topic: directory exists, STATUS.md is garbage.
    let bad_dir = dir.path().join("__threads__").join("broken");
    fs::create_dir_all(&bad_dir).unwrap();
    fs::write(bad_dir.join("STATUS.md"), "this is not yaml\n").unwrap();
    fs::write(bad_dir.join("INTENT.md"), "i\n").unwrap();
    fs::write(bad_dir.join("INBOX.md"), "").unwrap();
    fs::write(bad_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();

    let reports = validate_project(dir.path()).unwrap();
    assert_eq!(reports.len(), 2);
    let broken = reports
        .iter()
        .find(|r| r.topic == "broken")
        .expect("broken topic must appear");
    assert_eq!(broken.violations.len(), 1);
    assert_eq!(
        broken.violations[0].code,
        ViolationCode::StatusFrontmatterSchema
    );
    let alpha = reports
        .iter()
        .find(|r| r.topic == "alpha")
        .expect("alpha topic must appear");
    assert!(alpha.is_clean());
}

#[test]
fn validate_aggregator_project_fails_when_threads_root_missing() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    // No __threads__/ dir created.
    let err = validate_project(dir.path()).expect_err("must fail without __threads__");
    let msg = format!("{err}");
    assert!(msg.contains("__threads__") || msg.contains("topic enumeration"));
}

// --- human rendering (via ValidateNoFixView) --------------------------------

#[test]
fn validate_aggregator_human_marks_clean_topic() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateNoFixView::from_reports(&reports);
    let doc = view.to_document();
    let color = ColorConfig::disabled();
    let text = HumanRenderer::new(&color).render(&doc);
    // Per-topic section + "clean" Severity::Ok word for a clean topic.
    assert!(text.contains("alpha"), "topic slug must appear: {text}");
    assert!(text.contains("clean"), "clean severity word must appear: {text}");
    // No retired glyphs.
    for &glyph in RETIRED_GLYPHS {
        assert!(!text.contains(glyph), "retired glyph `{glyph}` in: {text}");
    }
}

#[test]
fn validate_aggregator_human_lists_each_violation() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    fs::remove_file(&topic.questions_path).unwrap();

    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateNoFixView::from_reports(&reports);
    let doc = view.to_document();
    let color = ColorConfig::disabled();
    let text = HumanRenderer::new(&color).render(&doc);
    assert!(text.contains("alpha"), "topic slug must appear: {text}");
    assert!(text.contains("missing-pi-file"), "violation code must appear: {text}");
    assert!(text.contains("INBOX.md"), "INBOX.md path must appear: {text}");
    assert!(text.contains("QUESTIONS.md"), "QUESTIONS.md path must appear: {text}");
    // No raw ANSI escapes (color disabled).
    assert!(!text.contains('\x1b'), "no ANSI escapes with disabled color");
}

// --- LLM rendering (via ValidateNoFixView) ----------------------------------

#[test]
fn validate_aggregator_llm_output_has_required_keys() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateNoFixView::from_reports(&reports);
    let doc = view.to_document();
    let text = LlmRenderer::new().render(&doc);
    assert!(text.contains("alpha"), "topic slug must appear: {text}");
    assert!(!text.contains('\x1b'), "LLM output must be uncoloured");
}

#[test]
fn validate_aggregator_llm_output_contains_violation_code() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateNoFixView::from_reports(&reports);
    let doc = view.to_document();
    let text = LlmRenderer::new().render(&doc);
    assert!(text.contains("missing-pi-file"), "violation code must appear: {text}");
    assert!(text.contains("INBOX.md"), "file path must appear: {text}");
    assert!(!text.contains('\x1b'), "LLM output must be uncoloured");
}
