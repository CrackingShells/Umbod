//! Per-invariant validation primitive tests.
//!
//! Each test plants a synthetic broken topic in `tempdir()`, exercises
//! exactly one [`umbod::validate`] check, and asserts the violation
//! shape (or absence). Tests never reach into the host repo.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cycles::{
    create_cycle_dir, cycle_dir_path, store_cycle_hash_compat as store_cycle_hash,
    write_cycle_files, FinishCycleArgs, Outcome,
};
use umbod::topics::{enumerate_topics, Topic};
use umbod::validate::{
    check_conflict_markers, check_cycle_immutability, check_intent_present,
    check_intent_write_protection, check_pi_files_present, check_question_strike_drift,
    check_questions_format, check_status_schema, check_status_topic_matches_folder,
    scan_cycle_immutability, ViolationCode,
};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: byte-identical to the copies in
/// `validate_aggregator.rs` (a 2-way match). `cycle_immutability.rs`/`handoff_io.rs`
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

fn finalize_cycle(topic: &Topic, n: u32) {
    create_cycle_dir(topic, n).unwrap();
    // `write_cycle_files` seals whatever is already at
    // `<cycle_dir>/WORKLOG.md` in place; seed it before finalizing.
    fs::write(cycle_dir_path(topic, n).join("WORKLOG.md"), "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    let args = FinishCycleArgs {
        next_decision: "decide",
        artifacts: &empty,
        roadmap_refs: &empty,
        outcome: Outcome::Open,
    };
    write_cycle_files(topic, n, args).unwrap();
}

/// Commit an empty tree to `repo`'s `HEAD` and return the new `Oid`.
/// Shared by the immutability tests (to seed a taggable commit) and the
/// intent-write-protection tests (to seed a detachable commit).
fn commit_empty_tree(repo: &Repository) -> git2::Oid {
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    // Chain onto the current tip when there is one, so the helper can be
    // called repeatedly (one tag per sealed cycle).
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &parents)
        .unwrap()
}

/// Finalize cycle `n` of `topic`, tag it `cycle/<slug>/<NNN>` at an
/// empty-tree commit, and, when `store_hash` is set, store the
/// `refs/umbod/cycle-hashes/<slug>/<NNN>` ref. `store_hash = false`
/// models a clone that fetched the tags but not `refs/umbod/*`.
fn seal_and_tag(topic: &Topic, repo: &Repository, n: u32, store_hash: bool) {
    finalize_cycle(topic, n);
    if store_hash {
        let hash =
            umbod::cycles::compute_cycle_dir_hash(&cycle_dir_path(topic, n)).unwrap();
        store_cycle_hash(repo, &topic.slug, n, &hash).unwrap();
    }
    let oid = commit_empty_tree(repo);
    umbod::git_ops::tag_cycle(repo, &topic.slug, n, oid).unwrap();
}

fn make_writable(path: &Path) {
    let mut perms = fs::metadata(path).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        perms.set_mode(0o644);
    }
    #[cfg(not(unix))]
    {
        perms.set_readonly(false);
    }
    fs::set_permissions(path, perms).unwrap();
}

// --- check_status_schema ----------------------------------------------------

#[test]
fn validate_checks_status_schema_passes_on_valid_topic() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert!(check_status_schema(&topic).is_ok());
}

#[test]
fn validate_checks_status_schema_flags_missing_frontmatter() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(&topic.status_path, "no frontmatter at all\n").unwrap();
    let v = check_status_schema(&topic).expect_err("must flag missing frontmatter");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::StatusFrontmatterSchema);
    assert_eq!(v[0].file, topic.status_path);
}

#[test]
fn validate_checks_status_schema_flags_empty_topic_field() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.status_path,
        "---\ntopic: \nstate: active\n---\nbody\n",
    )
    .unwrap();
    let v = check_status_schema(&topic).expect_err("empty topic must fail");
    assert_eq!(v[0].code, ViolationCode::StatusFrontmatterSchema);
}

// --- check_questions_format -------------------------------------------------

#[test]
fn validate_checks_questions_passes_on_well_formed_file() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 Why?\n*answer:* because.\n",
    )
    .unwrap();
    assert!(check_questions_format(&topic).is_ok());
}

#[test]
fn validate_checks_questions_flags_missing_answer_block() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 Prompt only\nno answer line\n",
    )
    .unwrap();
    let v = check_questions_format(&topic).expect_err("missing *answer:* must fail");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::QuestionsMalformed);
    assert_eq!(v[0].file, topic.questions_path);
}

#[test]
fn validate_checks_questions_flags_duplicate_q_id() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 First?\n*answer:*\n\n## Q-001 Second?\n*answer:*\n",
    )
    .unwrap();
    let v = check_questions_format(&topic).expect_err("dup id must fail");
    assert_eq!(v[0].code, ViolationCode::QuestionsMalformed);
}

// --- check_question_strike_drift (ripple-integrity, D6/D13) -----------------

#[test]
fn validate_checks_strike_drift_passes_on_consistent_file() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n\
         ## Q-001 open, no strike, no tombstone?\n*answer:*\n\n\
         ## Q-002 ~~struck AND tombstoned?~~\n\
         *dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n",
    )
    .unwrap();
    assert!(check_question_strike_drift(&topic).is_ok());
}

#[test]
fn validate_checks_strike_drift_flags_strike_without_tombstone() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 ~~is this struck?~~\n*answer:*\n\n",
    )
    .unwrap();
    let v = check_question_strike_drift(&topic).expect_err("struck header with no tombstone must flag");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::QuestionStrikeDrift);
    assert_eq!(v[0].file, topic.questions_path);
    assert!(v[0].message.contains("Q-001"));
}

#[test]
fn validate_checks_strike_drift_flags_tombstone_without_strike() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    // Hand-edited: the tombstone is present but the header was never
    // struck — e.g. a hand-authored dismissal rather than one written
    // through `apply_mutation`, which always writes both together.
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 was this struck?\n\
         *dismissed: moot \u{2014} PI, 2026-06-01*\n*answer:*\n\n",
    )
    .unwrap();
    let v = check_question_strike_drift(&topic).expect_err("tombstone with no struck header must flag");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::QuestionStrikeDrift);
    assert!(v[0].message.contains("Q-001"));
}

#[test]
fn validate_checks_strike_drift_does_not_flag_legit_strike_content() {
    // A `~~inner~~` fragment that does NOT wrap the WHOLE prompt (only
    // an outer, full-prompt `~~…~~` counts as "struck" — mirroring the
    // parser's own `strip_outer_strike` guard) must not be flagged as
    // drift. A whole-prompt strike with no tombstone IS the drift this
    // check exists to catch (see the sibling test above); this pins the
    // narrower, non-drift case so the check doesn't over-fire on any
    // literal `~~` in a prompt.
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.questions_path,
        "# Questions\n\n## Q-001 is ~~this~~ still open?\n*answer:*\n\n",
    )
    .unwrap();
    assert!(
        check_question_strike_drift(&topic).is_ok(),
        "an inner ~~…~~ that does not wrap the whole prompt must not be flagged",
    );
}

// Branch alignment was a seventh primitive here pre-relocation. It now
// lives as a precondition of `umbod begin-cycle` — see
// `tests/cmd_begin_cycle.rs::cmd_begin_cycle_refuses_when_head_not_on_topic_branch`.

// --- check_cycle_immutability -----------------------------------------------

#[test]
fn validate_checks_cycle_immutability_passes_for_clean_cycle() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    seal_and_tag(&topic, &repo, 0, true);

    assert!(check_cycle_immutability(&topic, &repo).is_ok());
    let scan = scan_cycle_immutability(&topic, &repo);
    assert!(scan.violations.is_empty(), "{:?}", scan.violations);
    assert!(
        scan.advisories.is_empty(),
        "a tagged cycle with its ref present raises no advisory: {:?}",
        scan.advisories
    );
}

/// STRENGTHENED: the edited-sealed-file case of the hash-ref advisory
/// leaf. The ref IS present, so the edit must still be reported as
/// `CycleDirHashDrift` (not downgraded to an advisory), with no
/// advisory alongside it.
#[test]
fn validate_checks_cycle_immutability_flags_drift() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    seal_and_tag(&topic, &repo, 0, true);

    // Hand-edit HANDOFF.md to force a drift.
    let handoff = cycle_dir_path(&topic, 0).join("HANDOFF.md");
    make_writable(&handoff);
    fs::write(&handoff, "tampered\n").unwrap();

    let v = check_cycle_immutability(&topic, &repo).expect_err("drift must surface");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::CycleDirHashDrift);
    assert!(v[0].message.contains("drifted"), "{}", v[0].message);

    let scan = scan_cycle_immutability(&topic, &repo);
    assert_eq!(scan.violations.len(), 1);
    assert_eq!(scan.violations[0].code, ViolationCode::CycleDirHashDrift);
    assert!(scan.advisories.is_empty(), "{:?}", scan.advisories);
}

/// A tagged cycle whose `refs/umbod/cycle-hashes/...` ref is absent (a
/// clone fetches tags but not `refs/umbod/*`) is NOT drift: the check
/// passes and the fact surfaces as an advisory naming the ref. The
/// edited-file counterpart is `validate_checks_cycle_immutability_flags_drift`.
#[test]
fn missing_hash_ref_is_advisory_not_drift() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    seal_and_tag(&topic, &repo, 0, false);
    assert!(
        repo.find_reference("refs/umbod/cycle-hashes/alpha/000").is_err(),
        "fixture precondition: the hash ref must be absent"
    );

    assert!(
        check_cycle_immutability(&topic, &repo).is_ok(),
        "a missing hash ref must not be a violation"
    );
    let scan = scan_cycle_immutability(&topic, &repo);
    assert!(scan.violations.is_empty(), "{:?}", scan.violations);
    assert_eq!(scan.advisories.len(), 1, "{:?}", scan.advisories);
    let msg = &scan.advisories[0];
    assert!(msg.contains("cycle/alpha/000"), "tag named: {msg}");
    assert!(
        msg.contains("refs/umbod/cycle-hashes/alpha/000"),
        "missing ref named: {msg}"
    );
    assert!(
        msg.contains("immutability is not checked"),
        "states the consequence as a fact: {msg}"
    );
}

/// Only the tagged cycle without its ref is advised about; a sibling
/// cycle with its ref present is still checked (and clean).
#[test]
fn missing_hash_ref_advisory_is_per_cycle() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    seal_and_tag(&topic, &repo, 0, true);
    seal_and_tag(&topic, &repo, 1, false);

    let scan = scan_cycle_immutability(&topic, &repo);
    assert!(scan.violations.is_empty(), "{:?}", scan.violations);
    assert_eq!(scan.advisories.len(), 1, "{:?}", scan.advisories);
    assert!(scan.advisories[0].contains("alpha/001"), "{:?}", scan.advisories);
}

// --- check_intent_present ---------------------------------------------------

#[test]
fn validate_checks_intent_present_passes_when_non_empty() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert!(check_intent_present(&topic).is_ok());
}

#[test]
fn validate_checks_intent_present_flags_missing_file() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.intent_path).unwrap();
    let v = check_intent_present(&topic).expect_err("missing intent must fail");
    assert_eq!(v[0].code, ViolationCode::IntentMissing);
}

#[test]
fn validate_checks_intent_present_flags_empty_file() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(&topic.intent_path, "   \n\n").unwrap();
    let v = check_intent_present(&topic).expect_err("empty intent must fail");
    assert_eq!(v[0].code, ViolationCode::IntentMissing);
}

// --- check_intent_write_protection --------------------------------------
//
// `check_intent_write_protection` was refactored (umbod-matcher leaf,
// resolution_helpers) to gate on `git_ops::topic_slug_from_head` instead
// of an inline `shorthand().starts_with("topic/")` check. These two
// tests are the behaviour-preservation guard for that refactor: both
// no-op cases the inline version handled with separate branches
// (an unborn repo where `repo.head()` itself errors, and a detached
// HEAD whose shorthand does not carry the `topic/` prefix) must still
// resolve to `Ok(())`.

#[test]
fn validate_checks_intent_write_protection_noops_on_zero_commit_repo() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    // Fixture precondition: `init_repo` never commits, so `HEAD` is
    // unborn — `repo.head()` itself returns `Err`.
    assert!(
        repo.head().is_err(),
        "fixture precondition: repo must have zero commits"
    );
    assert!(
        check_intent_write_protection(&topic, &repo).is_ok(),
        "zero-commit repo must no-op, matching the pre-refactor inline check"
    );
}

#[test]
fn validate_checks_intent_write_protection_noops_on_detached_head() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    let oid = commit_empty_tree(&repo);
    repo.set_head_detached(oid).unwrap();
    // Fixture precondition: HEAD is detached, not on any branch.
    assert!(
        repo.head_detached().unwrap(),
        "fixture precondition: HEAD must be detached"
    );
    assert!(
        check_intent_write_protection(&topic, &repo).is_ok(),
        "detached HEAD must no-op, matching the pre-refactor inline check"
    );
}

// --- check_pi_files_present -------------------------------------------------

#[test]
fn validate_checks_pi_files_present_passes_when_all_present() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert!(check_pi_files_present(&topic).is_ok());
}

#[test]
fn validate_checks_pi_files_present_flags_missing_inbox() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    let v = check_pi_files_present(&topic).expect_err("missing INBOX must fail");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::MissingPiFile);
    assert_eq!(v[0].file, topic.inbox_path);
    // Messaging rule: the message is the fact, with no remedy attached.
    assert_eq!(v[0].message, "INBOX.md is missing");
}

#[test]
fn validate_checks_pi_files_present_flags_missing_questions() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.questions_path).unwrap();
    let v = check_pi_files_present(&topic).expect_err("missing QUESTIONS must fail");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::MissingPiFile);
}

#[test]
fn validate_checks_pi_files_present_flags_both_missing() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::remove_file(&topic.inbox_path).unwrap();
    fs::remove_file(&topic.questions_path).unwrap();
    let v = check_pi_files_present(&topic).expect_err("both missing must fail");
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|e| e.code == ViolationCode::MissingPiFile));
}

// --- check_status_topic_matches_folder --------------------------------------

fn write_status_topic(topic: &Topic, declared: &str) {
    fs::write(
        &topic.status_path,
        format!("---\ntopic: {declared}\nstate: active\n---\nbody\n"),
    )
    .unwrap();
}

#[test]
fn status_topic_matching_folder_passes() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    assert!(check_status_topic_matches_folder(&topic).is_ok());
}

#[test]
fn status_topic_mismatch_detected() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    write_status_topic(&topic, "other");
    let v = check_status_topic_matches_folder(&topic).expect_err("mismatch must fail");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::StatusTopicMismatch);
    assert_eq!(v[0].file, topic.status_path);
    assert_eq!(ViolationCode::StatusTopicMismatch.as_str(), "status-topic-mismatch");
    // Messaging rule: both values are stated as facts, no remedy.
    assert!(v[0].message.contains("`other`"), "{}", v[0].message);
    assert!(v[0].message.contains("`alpha`"), "{}", v[0].message);
}

/// A STATUS the schema check already rejects is not re-diagnosed here.
#[test]
fn status_topic_check_leaves_unparseable_status_to_schema_check() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(&topic.status_path, "not frontmatter\n").unwrap();
    assert!(check_status_topic_matches_folder(&topic).is_ok());
    assert!(check_status_schema(&topic).is_err());
}

// --- check_conflict_markers -------------------------------------------------

const TRIO: &str = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> topic/x\n";

/// Where the trio goes for each PI-written file the check scans.
enum Target {
    StatusBody,
    Intent,
    Inbox,
    Questions,
}

fn plant(topic: &Topic, target: &Target, content: &str) -> std::path::PathBuf {
    match target {
        Target::StatusBody => {
            fs::write(
                &topic.status_path,
                format!("---\ntopic: {}\nstate: active\n---\n{content}", topic.slug),
            )
            .unwrap();
            topic.status_path.clone()
        }
        Target::Intent => {
            fs::write(&topic.intent_path, content).unwrap();
            topic.intent_path.clone()
        }
        Target::Inbox => {
            fs::write(&topic.inbox_path, content).unwrap();
            topic.inbox_path.clone()
        }
        Target::Questions => {
            fs::write(&topic.questions_path, content).unwrap();
            topic.questions_path.clone()
        }
    }
}

const ALL_TARGETS: [Target; 4] = [
    Target::StatusBody,
    Target::Intent,
    Target::Inbox,
    Target::Questions,
];

#[test]
fn conflict_markers_detected_in_each_pi_file() {
    for target in &ALL_TARGETS {
        let dir = tempdir().unwrap();
        let topic = scaffold_topic(dir.path(), "alpha");
        assert!(check_conflict_markers(&topic).is_ok(), "clean scaffold");
        let file = plant(&topic, target, &format!("# Title\n\n{TRIO}"));
        let v = check_conflict_markers(&topic).expect_err("marker trio must fail");
        assert_eq!(v.len(), 1, "one violation per file: {v:?}");
        assert_eq!(v[0].code, ViolationCode::ConflictMarkers);
        assert_eq!(v[0].file, file);
        assert_eq!(ViolationCode::ConflictMarkers.as_str(), "conflict-markers");
        // The line is the opener's line in the FILE (STATUS counts the
        // frontmatter): `# Title` + blank, then the opener.
        let expected_line = match target {
            Target::StatusBody => 4 + 2 + 1,
            _ => 3,
        };
        assert_eq!(v[0].line, Some(expected_line), "opener line: {v:?}");
        // Messaging rule: the fact only, no remedy.
        assert!(v[0].message.contains("<<<<<<<"), "{}", v[0].message);
    }
}

/// The same trio inside a fenced code block is documentation, not a
/// conflict: backtick fences, tilde fences, a longer fence holding a
/// shorter one, and a fence left unclosed to the end of the file.
#[test]
fn conflict_markers_in_fenced_code_ignored() {
    let fenced = [
        format!("```\n{TRIO}```\n"),
        format!("```text\n{TRIO}```\n"),
        format!("~~~\n{TRIO}~~~\n"),
        format!("````\n```\n{TRIO}```\n````\n"),
        format!("```\n{TRIO}"),
    ];
    for target in &ALL_TARGETS {
        for content in &fenced {
            let dir = tempdir().unwrap();
            let topic = scaffold_topic(dir.path(), "alpha");
            plant(&topic, target, &format!("# Title\n\n{content}"));
            assert!(
                check_conflict_markers(&topic).is_ok(),
                "fenced trio must not flag: {content:?}"
            );
        }
    }
}

/// A fence that CLOSES ends the exemption: a trio after the closing
/// fence is a real conflict. Pins that fence tracking is not just
/// "the file contains a fence somewhere".
#[test]
fn conflict_markers_after_closed_fence_detected() {
    for content in [
        format!("```\nexample\n```\n\n{TRIO}"),
        format!("~~~\nexample\n~~~\n\n{TRIO}"),
        // A shorter run does not close a longer fence, but a run of
        // equal length does.
        format!("````\n```\n````\n{TRIO}"),
        // A different fence character does not close the fence.
        format!("```\n~~~\n```\n{TRIO}"),
    ] {
        let dir = tempdir().unwrap();
        let topic = scaffold_topic(dir.path(), "alpha");
        plant(&topic, &Target::Intent, &content);
        let v = check_conflict_markers(&topic)
            .expect_err(&format!("trio after a closed fence must flag: {content:?}"));
        assert_eq!(v[0].code, ViolationCode::ConflictMarkers);
    }
}

/// A lone `=======` is a legal setext H1 underline, however many times
/// it appears, with or without a stray opener or closer.
#[test]
fn setext_underline_not_a_conflict_marker() {
    for content in [
        "Heading\n=======\n\ntext\n".to_owned(),
        "One\n=======\n\nTwo\n=======\n".to_owned(),
        // Incomplete or out-of-order trios are not conflicts.
        "<<<<<<< HEAD\nours\n".to_owned(),
        "<<<<<<< HEAD\nours\n=======\ntheirs\n".to_owned(),
        "<<<<<<< HEAD\nours\n>>>>>>> x\n".to_owned(),
        ">>>>>>> x\n=======\n<<<<<<< HEAD\n".to_owned(),
        // Not line-anchored.
        "text <<<<<<< HEAD\n=======\n>>>>>>> x\n".to_owned(),
        "    <<<<<<< HEAD\n=======\n    >>>>>>> x\n".to_owned(),
    ] {
        for target in &ALL_TARGETS {
            let dir = tempdir().unwrap();
            let topic = scaffold_topic(dir.path(), "alpha");
            plant(&topic, target, &content);
            assert!(
                check_conflict_markers(&topic).is_ok(),
                "must not flag: {content:?}"
            );
        }
    }
}

/// STATUS: only the body below the closing frontmatter fence is
/// scanned. Markers inside the YAML make the frontmatter unparseable,
/// which `check_status_schema` reports under its own code.
#[test]
fn conflict_markers_in_status_yaml_left_to_schema_check() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    fs::write(
        &topic.status_path,
        format!("---\ntopic: alpha\n{TRIO}state: active\n---\nbody\n"),
    )
    .unwrap();
    assert!(check_conflict_markers(&topic).is_ok());
    let v = check_status_schema(&topic).expect_err("schema check reports it");
    assert_eq!(v[0].code, ViolationCode::StatusFrontmatterSchema);
}
