//! Integration tests for `cycles` Step 2 — HANDOFF / ARTIFACTS / WORKLOG
//! writers and frontmatter validation.
//!
//! Each test creates an isolated tempdir-rooted topic, builds the
//! [`FinishCycleArgs`], invokes `write_cycle_files`, and inspects the
//! resulting on-disk artifacts (frontmatter shape, body content,
//! read-only permission bits).

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use umbod::cli::CycleOutcome;
use umbod::cycles::{
    create_cycle_dir, cycle_dir_path, validate_handoff, write_cycle_files, CyclesError,
    FinishCycleArgs, HandoffFrontmatter, Outcome,
};
use umbod::topics::{enumerate_topics, Topic};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: differs from
/// `validate_aggregator.rs`/`validate_checks.rs`/`validate_fix.rs`'s
/// byte-identical trio only in the `INTENT.md` seed text ("intent\n" vs
/// "intent body\n") — a real, if small, divergence, so this copy is
/// left in place rather than assumed identical.
fn scaffold_topic(project_root: &Path, slug: &str) -> Topic {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    write_status_md(&topic_dir, slug);
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .expect("topic enumerable")
}

/// Hand-author `<cycle_dir>/WORKLOG.md` in place with `body`, mirroring
/// what an agent (or `begin-cycle`'s template) leaves on disk before
/// `finish-cycle` seals it. `write_cycle_files` no longer copies bytes
/// in from an external source path — it seals whatever is already at
/// `<cycle_dir>/WORKLOG.md` — so every happy-path test must seed this
/// file itself once `create_cycle_dir` has made the directory.
fn seed_worklog(cycle_dir: &Path, body: &str) {
    fs::write(cycle_dir.join("WORKLOG.md"), body).unwrap();
}

// Wrapper that produces FinishCycleArgs without a worklog path — the
// library no longer takes one; WORKLOG.md is sealed in place.
fn args_no_worklog<'a>(
    next_decision: &'a str,
    artifacts: &'a [String],
    roadmap_refs: &'a [String],
    outcome: Outcome,
) -> FinishCycleArgs<'a> {
    FinishCycleArgs {
        next_decision,
        artifacts,
        roadmap_refs,
        outcome,
    }
}

// --- happy path -------------------------------------------------------------

#[test]
fn handoff_io_writes_frontmatter_with_kebab_case_outcome() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    seed_worklog(&cycle_dir_path(&topic, 0), "## reasoning trail\nstep 1\n");
    let artifacts = vec!["__reports__/alpha/r1.md".to_owned()];
    let roadmap_refs = vec!["__roadmap__/alpha/leaf.md".to_owned()];
    let a = args_no_worklog(
        "investigate frame skew",
        &artifacts,
        &roadmap_refs,
        Outcome::ProposedResolution,
    );
    write_cycle_files(&topic, 0, a).unwrap();

    let raw = fs::read_to_string(topic.cycles_dir.join("cycle-000").join("HANDOFF.md")).unwrap();
    // Outcome must serialise kebab-case per the design.
    assert!(
        raw.contains("outcome: proposed-resolution"),
        "missing kebab-case outcome line; got:\n{raw}"
    );
    assert!(raw.starts_with("---\n"), "missing leading frame fence");
    assert!(raw.contains("\n---\n"), "missing closing frame fence");
    assert!(raw.contains("cycle: 0"));
    assert!(raw.contains("topic: alpha"));
    assert!(raw.contains("next_decision: investigate frame skew"));
    // Body summarises the outcome label too.
    assert!(raw.contains("Outcome: **proposed-resolution**"));
}

#[test]
fn handoff_io_writes_artifacts_and_roadmap_refs_lists() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 1).unwrap();
    seed_worklog(&cycle_dir_path(&topic, 1), "trail\n");
    let artifacts = vec![
        "__reports__/alpha/architecture.md".to_owned(),
        "src/foo.rs".to_owned(),
    ];
    let roadmap_refs = vec!["__roadmap__/alpha/step-1.md".to_owned()];
    let a = args_no_worklog("next", &artifacts, &roadmap_refs, Outcome::Open);
    write_cycle_files(&topic, 1, a).unwrap();

    let body = fs::read_to_string(topic.cycles_dir.join("cycle-001").join("ARTIFACTS.md")).unwrap();
    assert!(body.contains("- __reports__/alpha/architecture.md"));
    assert!(body.contains("- src/foo.rs"));
    assert!(body.contains("- __roadmap__/alpha/step-1.md"));
}

#[test]
fn handoff_io_writes_artifacts_placeholder_when_empty() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    seed_worklog(&cycle_dir_path(&topic, 0), "trail\n");
    let empty: Vec<String> = Vec::new();
    let a = args_no_worklog("next", &empty, &empty, Outcome::Open);
    write_cycle_files(&topic, 0, a).unwrap();

    let body = fs::read_to_string(topic.cycles_dir.join("cycle-000").join("ARTIFACTS.md")).unwrap();
    assert!(body.contains("## Artifacts\n\n(none)\n"));
    assert!(body.contains("## Roadmap refs\n\n(none)\n"));
}

#[test]
fn handoff_io_seals_existing_worklog_verbatim() {
    // Renamed from `handoff_io_copies_worklog_bytes_verbatim`: since
    // `write_cycle_files` no longer copies bytes in from an external
    // source path, this now pins the sealing half of that contract —
    // whatever body is already at `<cycle_dir>/WORKLOG.md` when
    // finish-cycle runs must survive untouched (not re-rendered, not
    // truncated), byte for byte.
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    let body = "line A\nline B\n# heading\nfinal\n";
    seed_worklog(&cycle_dir_path(&topic, 0), body);
    let empty: Vec<String> = Vec::new();
    let a = args_no_worklog("decide", &empty, &empty, Outcome::Open);
    write_cycle_files(&topic, 0, a).unwrap();

    let sealed = fs::read_to_string(topic.cycles_dir.join("cycle-000").join("WORKLOG.md")).unwrap();
    assert_eq!(sealed, body);
}

#[test]
#[cfg(unix)]
fn handoff_io_files_are_chmod_read_only_on_unix() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    seed_worklog(&cycle_dir_path(&topic, 0), "trail\n");
    let empty: Vec<String> = Vec::new();
    let a = args_no_worklog("decide", &empty, &empty, Outcome::Open);
    write_cycle_files(&topic, 0, a).unwrap();

    for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
        let p = topic.cycles_dir.join("cycle-000").join(name);
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o444, "{name}: expected 0444, got {mode:o}");
    }
}

// --- validation -------------------------------------------------------------

#[test]
fn handoff_io_validate_round_trip_returns_typed_frontmatter() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 3).unwrap();
    seed_worklog(&cycle_dir_path(&topic, 3), "trail\n");
    let artifacts = vec!["a.md".to_owned()];
    let roadmap_refs = vec!["r.md".to_owned()];
    let a = args_no_worklog("D", &artifacts, &roadmap_refs, Outcome::BlockedOnQuestions);
    write_cycle_files(&topic, 3, a).unwrap();

    let path = topic.cycles_dir.join("cycle-003").join("HANDOFF.md");
    let fm: HandoffFrontmatter = validate_handoff(&path).unwrap();
    assert_eq!(fm.cycle, 3);
    assert_eq!(fm.topic, "alpha");
    assert_eq!(fm.next_decision, "D");
    assert_eq!(fm.outcome, CycleOutcome::BlockedOnQuestions);
    assert_eq!(fm.artifacts, vec!["a.md".to_owned()]);
    assert_eq!(fm.roadmap_refs, vec!["r.md".to_owned()]);
}

#[test]
fn handoff_io_validate_rejects_missing_leading_fence() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("HANDOFF.md");
    fs::write(&p, "no frontmatter here\n").unwrap();
    let err = validate_handoff(&p).unwrap_err();
    assert!(
        matches!(err, CyclesError::InvalidHandoff { .. }),
        "got: {err:?}"
    );
}

#[test]
fn handoff_io_validate_rejects_unterminated_frontmatter() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("HANDOFF.md");
    fs::write(&p, "---\ncycle: 1\ntopic: alpha\n").unwrap();
    let err = validate_handoff(&p).unwrap_err();
    assert!(
        matches!(err, CyclesError::InvalidHandoff { .. }),
        "got: {err:?}"
    );
}

#[test]
fn handoff_io_validate_rejects_empty_topic() {
    // A frontmatter that parses but fails schema check.
    let dir = tempdir().unwrap();
    let p = dir.path().join("HANDOFF.md");
    let raw = "---\ncycle: 1\ntopic: \"\"\nartifacts: []\nroadmap_refs: []\nnext_decision: x\noutcome: open\n---\nbody\n";
    fs::write(&p, raw).unwrap();
    let err = validate_handoff(&p).unwrap_err();
    assert!(
        matches!(err, CyclesError::InvalidHandoff { .. }),
        "got: {err:?}"
    );
}

#[test]
fn handoff_io_write_refuses_when_cycle_dir_missing() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let empty: Vec<String> = Vec::new();
    let a = args_no_worklog("decide", &empty, &empty, Outcome::Open);
    // Note: we never called create_cycle_dir, so cycle-000 is absent.
    let err = write_cycle_files(&topic, 0, a).unwrap_err();
    assert!(matches!(err, CyclesError::Io { .. }), "got: {err:?}");
}

#[test]
fn handoff_io_write_refuses_when_next_decision_blank() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    create_cycle_dir(&topic, 0).unwrap();
    // No WORKLOG.md seeded either — irrelevant here, since field
    // validation runs before the WORKLOG existence check and must be
    // the error surfaced.
    let empty: Vec<String> = Vec::new();
    let a = args_no_worklog("   ", &empty, &empty, Outcome::Open);
    let err = write_cycle_files(&topic, 0, a).unwrap_err();
    assert!(
        matches!(err, CyclesError::InvalidHandoff { .. }),
        "got: {err:?}"
    );
}
