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
    check_cycle_immutability, check_intent_present, check_intent_write_protection,
    check_orphan_cycles, check_pi_files_present, check_question_strike_drift,
    check_questions_format, check_status_schema, ViolationCode,
};

// --- fixtures ---------------------------------------------------------------

fn write_status_md(topic_dir: &Path, slug: &str) {
    let raw = format!("---\ntopic: {slug}\nstate: active\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
}

/// NOT moved to `tests/common`: byte-identical to the copies in
/// `validate_aggregator.rs` and `validate_fix.rs` (a 3-way match). `cycle_immutability.rs`/`handoff_io.rs`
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

// --- check_orphan_cycles ----------------------------------------------------

#[test]
fn validate_checks_orphan_cycles_passes_when_no_cycles() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    assert!(check_orphan_cycles(&topic, &repo).is_ok());
}

#[test]
fn validate_checks_orphan_cycles_flags_finalized_dir_without_tag() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    finalize_cycle(&topic, 0);
    // Tag intentionally omitted → orphan.
    let v = check_orphan_cycles(&topic, &repo).expect_err("orphan must surface");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::OrphanCycleDir);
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
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let hash = umbod::cycles::compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, &topic.slug, 0, &hash).unwrap();
    // Need a corresponding cycle tag so the check sees it as finalized.
    // We use the latest commit on HEAD (which is empty here, so create
    // one) — borrow git_ops's tagger via a minimal commit.
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    umbod::git_ops::tag_cycle(&repo, &topic.slug, 0, oid).unwrap();

    assert!(check_cycle_immutability(&topic, &repo).is_ok());
}

#[test]
fn validate_checks_cycle_immutability_flags_drift() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    finalize_cycle(&topic, 0);
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let hash = umbod::cycles::compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, &topic.slug, 0, &hash).unwrap();
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    umbod::git_ops::tag_cycle(&repo, &topic.slug, 0, oid).unwrap();

    // Hand-edit HANDOFF.md to force a drift.
    let handoff = cycle_dir.join("HANDOFF.md");
    make_writable(&handoff);
    fs::write(&handoff, "tampered\n").unwrap();

    let v = check_cycle_immutability(&topic, &repo).expect_err("drift must surface");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::CycleDirHashDrift);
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

/// Commit an empty tree to `repo`'s `HEAD` and return the new `Oid`.
/// Mirrors the empty-tree-commit idiom already used by the
/// `check_cycle_immutability` tests above, factored out here because
/// this section needs it twice (once to seed a detachable commit, once
/// implicitly via the zero-commit test's *absence* of this call).
fn commit_empty_tree(repo: &Repository) -> git2::Oid {
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap()
}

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
