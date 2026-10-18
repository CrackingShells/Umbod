//! Aggregator and reports tests for `umbod::validate`.
//!
//! Each test plants a synthetic project root in `tempdir()`, runs
//! [`validate_topic`] / [`validate_project`], and inspects the
//! aggregated [`ValidationReport`] structure.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cycles::{create_cycle_dir, cycle_dir_path, write_cycle_files, FinishCycleArgs, Outcome};
use umbod::topics::{enumerate_topics, Topic};
use umbod::commands::pi::validate::ValidateView;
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
/// `validate_checks.rs` (a 2-way match). `cycle_immutability.rs`/`handoff_io.rs`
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
    assert_eq!(report.checks_run, 10);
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
    assert_eq!(report.checks_run, 10);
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
    assert_eq!(report.checks_run, 10);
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
    // A parseable sibling whose STATUS `topic` differs from its folder:
    // the lenient walk must still run the full check set on it. (Scaffolded
    // before the broken topic exists, since `scaffold_topic` enumerates
    // strictly.)
    let gamma = scaffold_topic(dir.path(), "gamma");
    fs::write(
        &gamma.status_path,
        "---\ntopic: other\nstate: active\n---\nbody\n",
    )
    .unwrap();
    // Plant a broken topic: directory exists, STATUS.md is garbage.
    let bad_dir = dir.path().join("__threads__").join("broken");
    fs::create_dir_all(&bad_dir).unwrap();
    fs::write(bad_dir.join("STATUS.md"), "this is not yaml\n").unwrap();
    fs::write(bad_dir.join("INTENT.md"), "i\n").unwrap();
    fs::write(bad_dir.join("INBOX.md"), "").unwrap();
    fs::write(bad_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();

    let reports = validate_project(dir.path()).unwrap();
    assert_eq!(reports.len(), 3);
    let gamma_report = reports
        .iter()
        .find(|r| r.topic == "gamma")
        .expect("gamma topic must appear");
    let gamma_codes: Vec<ViolationCode> =
        gamma_report.violations.iter().map(|v| v.code).collect();
    assert_eq!(gamma_codes, vec![ViolationCode::StatusTopicMismatch]);
    assert_eq!(gamma_report.checks_run, 10);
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

// --- human rendering (via ValidateView) --------------------------------

#[test]
fn validate_aggregator_human_marks_clean_topic() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateView::from_reports(&reports);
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
    let view = ValidateView::from_reports(&reports);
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

// --- LLM rendering (via ValidateView) ----------------------------------

#[test]
fn validate_aggregator_llm_output_has_required_keys() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let view = ValidateView::from_reports(&reports);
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
    let view = ValidateView::from_reports(&reports);
    let doc = view.to_document();
    let text = LlmRenderer::new().render(&doc);
    assert!(text.contains("missing-pi-file"), "violation code must appear: {text}");
    assert!(text.contains("INBOX.md"), "file path must appear: {text}");
    assert!(!text.contains('\x1b'), "LLM output must be uncoloured");
}

// --- new detections through the aggregator --------------------------------

/// The strict (all-STATUS-parse) path reports a `topic`/folder mismatch
/// and a conflict-marker trio, each under its own code, in the same
/// per-topic report; checks_run counts both new checks.
#[test]
fn validate_aggregator_strict_path_reports_topic_mismatch_and_conflict_markers() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.status_path,
        "---\ntopic: other\nstate: active\n---\nbody\n",
    )
    .unwrap();
    fs::write(
        &topic.inbox_path,
        "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> topic/x\n",
    )
    .unwrap();

    let reports = validate_project(dir.path()).unwrap();
    assert_eq!(reports.len(), 1);
    let codes: Vec<ViolationCode> = reports[0].violations.iter().map(|v| v.code).collect();
    assert_eq!(
        codes,
        vec![ViolationCode::StatusTopicMismatch, ViolationCode::ConflictMarkers],
        "check order is part of the report contract"
    );
    assert_eq!(reports[0].checks_run, 10);
    assert!(reports[0].advisories.is_empty());
}

/// Finalize cycle 0 of `topic` and tag it at an empty-tree commit,
/// WITHOUT storing the `refs/umbod/cycle-hashes` ref (a clone fetches
/// tags, not `refs/umbod/*`).
fn tag_sealed_cycle_without_hash_ref(topic: &Topic, repo: &Repository) {
    create_cycle_dir(topic, 0).unwrap();
    fs::write(cycle_dir_path(topic, 0).join("WORKLOG.md"), "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    write_cycle_files(
        topic,
        0,
        FinishCycleArgs {
            next_decision: "decide",
            artifacts: &empty,
            roadmap_refs: &empty,
            outcome: Outcome::Open,
        },
    )
    .unwrap();
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    umbod::git_ops::tag_cycle(repo, &topic.slug, 0, oid).unwrap();
}

/// A missing hash ref is an advisory: the topic stays clean, and the
/// advisory reaches the JSON envelope (per-report and flat, empty
/// arrays when none) and the human `note:` line.
#[test]
fn validate_aggregator_missing_hash_ref_is_advisory_in_json_and_human() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    let clean_json = {
        let reports = validate_project(dir.path()).unwrap();
        serde_json::to_value(ValidateView::from_reports(&reports)).unwrap()
    };
    assert_eq!(clean_json["advisories"], serde_json::json!([]));
    assert_eq!(clean_json["reports"][0]["advisories"], serde_json::json!([]));

    tag_sealed_cycle_without_hash_ref(&topic, &repo);
    let reports = validate_project(dir.path()).unwrap();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].is_clean(), "advisory is not a violation: {:?}", reports[0]);
    assert_eq!(reports[0].advisories.len(), 1, "{:?}", reports[0].advisories);
    assert_eq!(reports[0].checks_run, 10);

    let view = ValidateView::from_reports(&reports);
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["violations"], serde_json::json!([]));
    let flat = json["advisories"].as_array().expect("advisories array");
    assert_eq!(flat.len(), 1);
    assert_eq!(flat[0]["topic"], "alpha");
    let message = flat[0]["message"].as_str().unwrap();
    assert!(message.contains("refs/umbod/cycle-hashes/alpha/000"), "{message}");
    assert_eq!(
        json["reports"][0]["advisories"],
        serde_json::json!([message]),
        "per-report advisories carry the same text"
    );

    let color = ColorConfig::disabled();
    let text = HumanRenderer::new(&color).render(&view.to_document());
    assert!(text.contains("note:"), "advisory renders as a note line: {text}");
    assert!(text.contains("refs/umbod/cycle-hashes/alpha/000"), "{text}");
    assert!(text.contains("clean"), "topic stays clean: {text}");
}
