//! Integration tests for STATUS.md frontmatter round-trip I/O.
//!
//! Each test writes a STATUS.md into a `tempfile::tempdir`, parses it
//! back, and checks both the typed struct and (for round-trip cases)
//! the body string. Schema-violation tests assert the exact error
//! variant so a regression in `validate` is caught with a precise
//! signal, not a generic "test broke".

use std::fs;
use tempfile::tempdir;
use umbod::state::{
    parse_status, write_status, Priority, ReviewCadence, StatusError, StatusFrontmatter, TopicState,
};

fn sample_fm() -> StatusFrontmatter {
    StatusFrontmatter {
        topic: "crp-structure-function".to_owned(),
        state: TopicState::Active,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    }
}

#[test]
fn status_io_round_trip_preserves_typed_fields() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let fm = sample_fm();
    let body = "# crp-structure-function\n\nA short human summary.\n";
    write_status(&path, &fm, body).unwrap();
    let (parsed, parsed_body) = parse_status(&path).unwrap();
    assert_eq!(parsed, fm);
    assert_eq!(parsed_body, body);
}

#[test]
fn status_io_round_trip_with_optional_fields_set() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let mut fm = sample_fm();
    fm.priority = Priority::High;
    fm.review_cadence = ReviewCadence::OnMilestones;
    fm.stall_threshold = 5;
    fm.escalation_reason = Some("PI confirmation needed on disulfide topology".to_owned());
    fm.proposed_resolution = true;
    let body = "Body line one.\nBody line two.\n";
    write_status(&path, &fm, body).unwrap();
    let (parsed, parsed_body) = parse_status(&path).unwrap();
    assert_eq!(parsed, fm);
    assert_eq!(parsed_body, body);
}

#[test]
fn status_io_kebab_case_serialization_on_disk() {
    // Verify the YAML on disk uses kebab-case spellings — these are the
    // contract with PIs hand-editing STATUS.md.
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let mut fm = sample_fm();
    fm.state = TopicState::NeedsPiReview;
    fm.review_cadence = ReviewCadence::OnMilestones;
    write_status(&path, &fm, "").unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.contains("state: needs-pi-review"), "raw was: {raw}");
    assert!(raw.contains("review_cadence: on-milestones"), "raw was: {raw}");
    assert!(raw.starts_with("---\n"));
    assert!(raw.contains("\n---\n"));
}

#[test]
fn status_io_defaults_apply_when_optional_fields_absent() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let raw = "---\ntopic: errands\nstate: active\n---\nBody.\n";
    fs::write(&path, raw).unwrap();
    let (fm, body) = parse_status(&path).unwrap();
    assert_eq!(fm.topic, "errands");
    assert_eq!(fm.state, TopicState::Active);
    assert_eq!(fm.priority, Priority::Normal);
    assert_eq!(fm.review_cadence, ReviewCadence::PerCycle);
    assert_eq!(fm.stall_threshold, 3);
    assert_eq!(fm.escalation_reason, None);
    assert!(!fm.proposed_resolution);
    assert_eq!(body, "Body.\n");
}

#[test]
fn status_io_rejects_missing_frontmatter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    fs::write(&path, "no frontmatter here\n").unwrap();
    let err = parse_status(&path).unwrap_err();
    assert!(
        matches!(err, StatusError::MissingFrontmatter { .. }),
        "got: {err:?}"
    );
}

#[test]
fn status_io_rejects_unterminated_frontmatter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    fs::write(&path, "---\ntopic: errands\nstate: active\n").unwrap();
    let err = parse_status(&path).unwrap_err();
    assert!(
        matches!(err, StatusError::UnterminatedFrontmatter { .. }),
        "got: {err:?}"
    );
}

#[test]
fn status_io_rejects_invalid_yaml() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    // `state: not-a-real-state` will fail the kebab-case enum tag.
    let raw = "---\ntopic: errands\nstate: not-a-real-state\n---\n";
    fs::write(&path, raw).unwrap();
    let err = parse_status(&path).unwrap_err();
    assert!(matches!(err, StatusError::Yaml { .. }), "got: {err:?}");
}

#[test]
fn status_io_rejects_empty_topic() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let raw = "---\ntopic: \"\"\nstate: active\n---\n";
    fs::write(&path, raw).unwrap();
    let err = parse_status(&path).unwrap_err();
    assert!(matches!(err, StatusError::Schema { .. }), "got: {err:?}");
}

#[test]
fn status_io_rejects_zero_stall_threshold() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let raw = "---\ntopic: errands\nstate: active\nstall_threshold: 0\n---\n";
    fs::write(&path, raw).unwrap();
    let err = parse_status(&path).unwrap_err();
    assert!(matches!(err, StatusError::Schema { .. }), "got: {err:?}");
}

#[test]
fn status_io_write_validates_before_writing() {
    // Schema violation must be reported without producing a half-written
    // .tmp file — confirms the validate-before-create ordering.
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let mut fm = sample_fm();
    fm.topic = String::new();
    let err = write_status(&path, &fm, "body").unwrap_err();
    assert!(matches!(err, StatusError::Schema { .. }), "got: {err:?}");
    assert!(!path.exists(), "STATUS.md must not be created on schema error");
    let tmp_path = dir.path().join(".STATUS.md.tmp");
    assert!(
        !tmp_path.exists(),
        "temp artefact must not be left behind on schema error"
    );
}

#[test]
fn status_io_write_replaces_existing_file_atomically() {
    // Round-trip twice; confirm the second write fully replaces the first.
    let dir = tempdir().unwrap();
    let path = dir.path().join("STATUS.md");
    let fm1 = sample_fm();
    write_status(&path, &fm1, "first body\n").unwrap();
    let mut fm2 = sample_fm();
    fm2.priority = Priority::Low;
    fm2.proposed_resolution = true;
    write_status(&path, &fm2, "second body\n").unwrap();
    let (parsed, body) = parse_status(&path).unwrap();
    assert_eq!(parsed, fm2);
    assert_eq!(body, "second body\n");
    // Temp file must not linger after a successful rename.
    let tmp_path = dir.path().join(".STATUS.md.tmp");
    assert!(!tmp_path.exists(), "temp file must not linger after rename");
}
