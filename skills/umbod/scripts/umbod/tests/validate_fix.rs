//! Constrained `--fix` tests for `umbod::validate::fix_violations`.
//!
//! Asserts:
//! - dry-run (`confirm == false`) writes nothing;
//! - live (`confirm == true`) writes only for the auto-fixable codes;
//! - every never-auto-fix code records a `FixSkipped` entry with no
//!   filesystem mutation.

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::topics::{enumerate_topics, Topic};
use umbod::commands::pi::validate::ValidateFixView;
use umbod::ux::color::ColorConfig;
use umbod::ux::render::human::HumanRenderer;
use umbod::validate::{
    fix_violations, validate_project, validate_topic, FixApplied, FixSkipped, ValidationReport,
    Violation, ViolationCode,
};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: byte-identical to the copies in
/// `validate_aggregator.rs` and `validate_checks.rs` (a 3-way match). `cycle_immutability.rs`/`handoff_io.rs`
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

/// Build a single-topic [`ValidationReport`] from a synthetic
/// violation list — bypasses [`validate_project`] so tests of
/// "what does fix_violations do with code X" can be hermetic.
fn report_with(topic: &str, violations: Vec<Violation>) -> ValidationReport {
    ValidationReport {
        topic: topic.to_owned(),
        violations,
        checks_run: 1,
    }
}

fn whole_file(file: PathBuf, code: ViolationCode, message: &str) -> Violation {
    Violation {
        file,
        line: None,
        code,
        message: message.to_owned(),
    }
}

// --- dry-run vs live --------------------------------------------------------

#[test]
fn validate_fix_dry_run_writes_nothing() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();

    let reports = validate_project(dir.path()).unwrap();
    let summary = fix_violations(&reports, false).unwrap();
    assert!(summary.dry_run);
    assert_eq!(summary.fixes_applied.len(), 1);
    assert_eq!(
        summary.fixes_applied[0].code,
        ViolationCode::MissingPiFile
    );
    // INBOX.md still missing.
    assert!(!topic.inbox_path.exists());
}

#[test]
fn validate_fix_live_recreates_missing_inbox() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();

    let reports = validate_project(dir.path()).unwrap();
    let summary = fix_violations(&reports, true).unwrap();
    assert!(!summary.dry_run);
    assert_eq!(summary.fixes_applied.len(), 1);
    assert!(topic.inbox_path.exists());
    let content = fs::read_to_string(&topic.inbox_path).unwrap();
    assert_eq!(content, "# Inbox\n");
}

#[test]
fn validate_fix_live_recreates_missing_questions() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.questions_path).unwrap();

    let reports = validate_project(dir.path()).unwrap();
    let summary = fix_violations(&reports, true).unwrap();
    assert_eq!(summary.fixes_applied.len(), 1);
    let content = fs::read_to_string(&topic.questions_path).unwrap();
    assert_eq!(content, "# Questions\n");
}

// --- StatusFrontmatterSchema fix --------------------------------------------

#[test]
fn validate_fix_status_inserts_default_stall_threshold() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    // Plant a STATUS that is missing `stall_threshold` field but has
    // `topic` and `state`. (The default `serde(default)` already
    // covers this in the parser, so to make it actually fail
    // validation we need a different missing-field case. Instead, set
    // `stall_threshold` to 0 — but that fails our validate(), which
    // returns Err(Schema). Better: drop `stall_threshold` and the
    // schema parses cleanly anyway because of `serde(default)`. So
    // for the test we exercise `plan_status_fix` directly via a
    // synthetic report.)
    //
    // The real-world auto-fix case is "YAML re-emit": the file is
    // valid but the PI hand-edited it with bad indentation. We force
    // the violation into existence by injecting it synthetically.
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.status_path.clone(),
            ViolationCode::StatusFrontmatterSchema,
            "synthetic",
        )],
    );
    let summary = fix_violations(&[report], true).unwrap();
    assert_eq!(summary.fixes_applied.len(), 1);
    assert_eq!(
        summary.fixes_applied[0].code,
        ViolationCode::StatusFrontmatterSchema
    );
    // STATUS.md should now contain `priority`, `review_cadence`, and
    // `stall_threshold` (defaults inserted by re-emit).
    let content = fs::read_to_string(&topic.status_path).unwrap();
    assert!(content.contains("stall_threshold"));
    assert!(content.contains("priority"));
}

#[test]
fn validate_fix_status_skips_when_state_is_invalid() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    // Corrupt STATUS with an invalid state enum value — never
    // auto-fixed (would require guessing).
    fs::write(
        &topic.status_path,
        "---\ntopic: alpha\nstate: not-a-real-state\n---\nbody\n",
    )
    .unwrap();
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.status_path.clone(),
            ViolationCode::StatusFrontmatterSchema,
            "synthetic",
        )],
    );
    let prior = fs::read_to_string(&topic.status_path).unwrap();
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
    assert_eq!(
        summary.fixes_skipped[0].code,
        ViolationCode::StatusFrontmatterSchema
    );
    // File unchanged.
    let after = fs::read_to_string(&topic.status_path).unwrap();
    assert_eq!(prior, after);
}

#[test]
fn validate_fix_status_skips_when_topic_is_missing() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.status_path,
        "---\nstate: active\n---\nbody\n",
    )
    .unwrap();
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.status_path.clone(),
            ViolationCode::StatusFrontmatterSchema,
            "synthetic",
        )],
    );
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
}

// --- Never-auto-fix codes ---------------------------------------------------

#[test]
fn validate_fix_skips_questions_malformed() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.questions_path.clone(),
            ViolationCode::QuestionsMalformed,
            "missing answer",
        )],
    );
    let prior = fs::read_to_string(&topic.questions_path).unwrap();
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
    assert_eq!(
        summary.fixes_skipped[0].code,
        ViolationCode::QuestionsMalformed
    );
    let after = fs::read_to_string(&topic.questions_path).unwrap();
    assert_eq!(prior, after);
}

#[test]
fn validate_fix_skips_intent_missing() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.intent_path).unwrap();
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.intent_path.clone(),
            ViolationCode::IntentMissing,
            "no brief",
        )],
    );
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
    assert_eq!(
        summary.fixes_skipped[0].code,
        ViolationCode::IntentMissing
    );
    // INTENT not auto-created.
    assert!(!topic.intent_path.exists());
}

#[test]
fn validate_fix_skips_orphan_cycle_dir() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.cycles_dir.clone(),
            ViolationCode::OrphanCycleDir,
            "no tag",
        )],
    );
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
    assert_eq!(
        summary.fixes_skipped[0].code,
        ViolationCode::OrphanCycleDir
    );
}

#[test]
fn validate_fix_skips_cycle_dir_hash_drift() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.cycles_dir.clone(),
            ViolationCode::CycleDirHashDrift,
            "drifted",
        )],
    );
    let summary = fix_violations(&[report], true).unwrap();
    assert!(summary.fixes_applied.is_empty());
    assert_eq!(summary.fixes_skipped.len(), 1);
    assert_eq!(
        summary.fixes_skipped[0].code,
        ViolationCode::CycleDirHashDrift
    );
}

// --- Combined / render (via ValidateFixView + HumanRenderer) ----------------

#[test]
fn validate_fix_render_describes_dry_run() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.inbox_path.clone(),
            ViolationCode::MissingPiFile,
            "missing",
        )],
    );
    let reports = [report];
    let summary = fix_violations(&reports, false).unwrap();
    let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
    let doc = view.to_document();
    let color = ColorConfig::disabled();
    let text = HumanRenderer::new(&color).render(&doc);
    assert!(text.contains("dry-run"), "expected dry-run: {text}");
    assert!(text.contains("would fix"), "expected would-fix verb: {text}");
    assert!(text.contains("missing-pi-file"), "expected code: {text}");
}

#[test]
fn validate_fix_render_describes_live_application() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    let report = report_with(
        "alpha",
        vec![whole_file(
            topic.inbox_path.clone(),
            ViolationCode::MissingPiFile,
            "missing",
        )],
    );
    let reports = [report];
    let summary = fix_violations(&reports, true).unwrap();
    let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
    let doc = view.to_document();
    let color = ColorConfig::disabled();
    let text = HumanRenderer::new(&color).render(&doc);
    assert!(!text.contains("dry-run"), "live mode must not say dry-run: {text}");
    assert!(text.contains("fixed"), "expected fixed verb: {text}");
}

// --- End-to-end via validate_project ---------------------------------------

#[test]
fn validate_fix_end_to_end_repairs_then_clean() {
    let dir = tempdir().unwrap();
    init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    fs::remove_file(&topic.questions_path).unwrap();

    // First pass — dry-run plan.
    let reports = validate_project(dir.path()).unwrap();
    let plan = fix_violations(&reports, false).unwrap();
    assert!(plan.dry_run);
    assert_eq!(plan.fixes_applied.len(), 2);
    assert!(!topic.inbox_path.exists());

    // Second pass — apply.
    let reports = validate_project(dir.path()).unwrap();
    let live = fix_violations(&reports, true).unwrap();
    assert!(!live.dry_run);
    assert_eq!(live.fixes_applied.len(), 2);
    assert!(topic.inbox_path.exists());
    assert!(topic.questions_path.exists());

    // Third pass — clean validate (no violations of the auto-fixed
    // codes; INTENT is still present so no IntentMissing).
    let repo = Repository::open(dir.path()).unwrap();
    let report = validate_topic(&topic, &repo, dir.path());
    assert!(
        report.is_clean(),
        "expected clean after fix, got: {report:?}"
    );
}

// Smoke: the FixApplied / FixSkipped types are PartialEq + Eq, useful
// for snapshot testing in downstream callers.
#[test]
fn validate_fix_summary_types_are_equatable() {
    let a = FixApplied {
        file: PathBuf::from("/tmp/a"),
        code: ViolationCode::MissingPiFile,
        change: "x".to_owned(),
    };
    let b = a.clone();
    assert_eq!(a, b);
    let s = FixSkipped {
        file: PathBuf::from("/tmp/a"),
        code: ViolationCode::IntentMissing,
        reason: "y".to_owned(),
    };
    let t = s.clone();
    assert_eq!(s, t);
}
