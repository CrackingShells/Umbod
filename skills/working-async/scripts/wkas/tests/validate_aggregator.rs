//! Aggregator and reports tests for `wkas::validate`.
//!
//! Each test plants a synthetic project root in `tempdir()`, runs
//! [`validate_topic`] / [`validate_project`], and inspects the
//! aggregated [`ValidationReport`] structure.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use wkas::topics::{enumerate_topics, Topic};
use wkas::validate::{
    report_human, report_json, validate_project, validate_topic, ViolationCode,
};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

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
        cfg.set_str("user.name", "wkas-test").unwrap();
        cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();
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
    assert_eq!(report.checks_run, 7);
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
    assert_eq!(report.checks_run, 7);
    let codes: Vec<ViolationCode> = report.violations.iter().map(|v| v.code).collect();
    assert!(codes.contains(&ViolationCode::IntentMissing));
    assert!(codes.contains(&ViolationCode::QuestionsMalformed));
}

#[test]
fn validate_aggregator_topic_runs_all_seven_checks_even_when_clean() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    let report = validate_topic(&topic, &repo, dir.path());
    // Every primitive contributed exactly one increment, regardless
    // of pass/fail outcome.
    assert_eq!(report.checks_run, 7);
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

// --- report_human -----------------------------------------------------------

#[test]
fn validate_aggregator_report_human_marks_clean_topic_with_ok() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let text = report_human(&reports);
    assert!(text.starts_with("OK    alpha"), "got: {text}");
    assert!(text.contains("summary: 1 topic(s), 0 violation(s)"));
}

#[test]
fn validate_aggregator_report_human_lists_each_violation() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    fs::remove_file(&topic.questions_path).unwrap();

    let reports = validate_project(dir.path()).unwrap();
    let text = report_human(&reports);
    assert!(text.starts_with("FAIL  alpha"), "got: {text}");
    assert!(text.contains("missing-pi-file"));
    assert!(text.contains("INBOX.md"));
    assert!(text.contains("QUESTIONS.md"));
    // Plain ASCII only — no color escapes, no Unicode glyphs.
    assert!(!text.contains('\x1b'));
}

// --- report_json ------------------------------------------------------------

#[test]
fn validate_aggregator_report_json_is_valid_array() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    scaffold_topic(dir.path(), "alpha");
    let reports = validate_project(dir.path()).unwrap();
    let json = report_json(&reports);
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert!(parsed.is_array());
    let arr = parsed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["topic"], "alpha");
    assert_eq!(arr[0]["checks_run"], 7);
    assert!(arr[0]["violations"].is_array());
}

#[test]
fn validate_aggregator_report_json_encodes_violation_fields() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    let reports = validate_project(dir.path()).unwrap();
    let json = report_json(&reports);
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    let violations = &parsed[0]["violations"];
    assert_eq!(violations.as_array().unwrap().len(), 1);
    let v = &violations[0];
    assert_eq!(v["code"], "missing-pi-file");
    assert!(v["file"].as_str().unwrap().ends_with("INBOX.md"));
    assert!(v["line"].is_null());
    assert!(v["message"].as_str().unwrap().contains("INBOX.md"));
}
