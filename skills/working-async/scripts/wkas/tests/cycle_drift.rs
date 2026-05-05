//! Integration tests for `cycles` Step 4 — concurrent-PI-edit drift detection.
//!
//! Exercises `detect_concurrent_pi_edit` (hash-only) and
//! `detect_concurrent_pi_edit_with_snapshot` (per-file identification
//! via the `refs/wkas/snapshots/<slug>/<NNN>` snapshot written by
//! `git_ops::write_pi_snapshot`).

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use wkas::cycles::{
    detect_concurrent_pi_edit, detect_concurrent_pi_edit_with_snapshot, DriftReport,
};
use wkas::git_ops::write_pi_snapshot;
use wkas::state::pi_files_hash;
use wkas::topics::{enumerate_topics, Topic};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

fn scaffold_topic(project_root: &Path, slug: &str) -> Topic {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug);
    fs::write(topic_dir.join("INTENT.md"), "intent v1\n").unwrap();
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

/// Snapshot the four PI files at the topic root into the snapshot ref
/// for `(slug, cycle)`. Mirrors what `wkas begin-cycle` will do in a
/// later leaf.
fn snapshot_pi_files(repo: &Repository, topic: &Topic, cycle: u32) {
    let names = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"];
    let files: Vec<(std::path::PathBuf, Vec<u8>)> = names
        .iter()
        .map(|n| {
            let p = topic.root.join(n);
            let bytes = fs::read(&p).unwrap_or_default();
            (std::path::PathBuf::from(n), bytes)
        })
        .collect();
    let refs: Vec<(&Path, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect();
    write_pi_snapshot(repo, &topic.slug, cycle, &refs).unwrap();
}

// --- detect_concurrent_pi_edit (hash-only) ----------------------------------

#[test]
fn cycle_drift_clean_when_no_changes() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let begin = pi_files_hash(&topic.root).unwrap();
    let report = detect_concurrent_pi_edit(&topic, begin).unwrap();
    assert!(report.is_clean(), "got: {report:?}");
    assert_eq!(report, DriftReport::default());
}

#[test]
fn cycle_drift_detects_intent_overwrite() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(topic.root.join("INTENT.md"), "intent v2\n").unwrap();
    let report = detect_concurrent_pi_edit(&topic, begin).unwrap();
    assert!(!report.is_clean());
    assert!(report.diff_summary.contains("PI files drifted"));
}

#[test]
fn cycle_drift_detects_inbox_overwrite() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(topic.root.join("INBOX.md"), "new entry\n").unwrap();
    let report = detect_concurrent_pi_edit(&topic, begin).unwrap();
    assert!(!report.is_clean());
}

#[test]
fn cycle_drift_detects_questions_overwrite() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(topic.root.join("QUESTIONS.md"), "# Questions\n## Q-001 hi\n*answer:*\n").unwrap();
    let report = detect_concurrent_pi_edit(&topic, begin).unwrap();
    assert!(!report.is_clean());
}

#[test]
fn cycle_drift_detects_status_overwrite() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let begin = pi_files_hash(&topic.root).unwrap();
    let raw = "---\ntopic: alpha\nstate: paused\n---\nbody\n";
    fs::write(topic.root.join("STATUS.md"), raw).unwrap();
    let report = detect_concurrent_pi_edit(&topic, begin).unwrap();
    assert!(!report.is_clean());
}

// --- detect_concurrent_pi_edit_with_snapshot (per-file detail) --------------

#[test]
fn cycle_drift_with_snapshot_clean_when_no_changes() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    snapshot_pi_files(&repo, &topic, 0);
    let begin = pi_files_hash(&topic.root).unwrap();
    let report = detect_concurrent_pi_edit_with_snapshot(&topic, &repo, 0, begin).unwrap();
    assert!(report.is_clean(), "got: {report:?}");
}

#[test]
fn cycle_drift_with_snapshot_identifies_intent_md() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    snapshot_pi_files(&repo, &topic, 0);
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(topic.root.join("INTENT.md"), "intent v2\n").unwrap();
    let report = detect_concurrent_pi_edit_with_snapshot(&topic, &repo, 0, begin).unwrap();
    assert!(!report.is_clean());
    let names: Vec<String> = report
        .drifted_files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["INTENT.md".to_owned()]);
    assert!(report.diff_summary.contains("INTENT.md"));
}

#[test]
fn cycle_drift_with_snapshot_identifies_multiple_files() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    snapshot_pi_files(&repo, &topic, 0);
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(topic.root.join("INTENT.md"), "intent v2\n").unwrap();
    fs::write(topic.root.join("INBOX.md"), "new\n").unwrap();
    let report = detect_concurrent_pi_edit_with_snapshot(&topic, &repo, 0, begin).unwrap();
    assert!(!report.is_clean());
    let mut names: Vec<String> = report
        .drifted_files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["INBOX.md".to_owned(), "INTENT.md".to_owned()]);
}

#[test]
fn cycle_drift_with_snapshot_identifies_questions_md() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    snapshot_pi_files(&repo, &topic, 0);
    let begin = pi_files_hash(&topic.root).unwrap();
    fs::write(
        topic.root.join("QUESTIONS.md"),
        "# Questions\n## Q-001 hi\n*answer:*\n",
    )
    .unwrap();
    let report = detect_concurrent_pi_edit_with_snapshot(&topic, &repo, 0, begin).unwrap();
    let names: Vec<String> = report
        .drifted_files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["QUESTIONS.md".to_owned()]);
}

#[test]
fn cycle_drift_with_snapshot_identifies_status_md() {
    let dir = tempdir().unwrap();
    let repo = init_repo(dir.path());
    let topic = scaffold_topic(dir.path(), "alpha");
    snapshot_pi_files(&repo, &topic, 0);
    let begin = pi_files_hash(&topic.root).unwrap();
    let raw = "---\ntopic: alpha\nstate: paused\n---\nbody\n";
    fs::write(topic.root.join("STATUS.md"), raw).unwrap();
    let report = detect_concurrent_pi_edit_with_snapshot(&topic, &repo, 0, begin).unwrap();
    let names: Vec<String> = report
        .drifted_files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["STATUS.md".to_owned()]);
}

// --- clean DriftReport behaviour --------------------------------------------

#[test]
fn cycle_drift_drift_report_is_clean_when_default() {
    let r = DriftReport::default();
    assert!(r.is_clean());
}

#[test]
fn cycle_drift_drift_report_dirty_when_files_listed() {
    let r = DriftReport {
        drifted_files: vec![std::path::PathBuf::from("INTENT.md")],
        diff_summary: "x".to_owned(),
    };
    assert!(!r.is_clean());
}
