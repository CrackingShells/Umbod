//! Per-invariant validation primitive tests.
//!
//! Each test plants a synthetic broken topic in `tempdir()`, exercises
//! exactly one [`wkas::validate`] check, and asserts the violation
//! shape (or absence). Tests never reach into the host repo.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use wkas::cycles::{
    create_cycle_dir, store_cycle_hash, write_cycle_files, FinishCycleArgs, Outcome,
};
use wkas::topics::{enumerate_topics, Topic};
use wkas::validate::{
    check_branch_alignment, check_cycle_immutability, check_intent_present, check_orphan_cycles,
    check_pi_files_present, check_questions_format, check_status_schema, ViolationCode,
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

fn finalize_cycle(topic: &Topic, n: u32, dir_for_worklog: &Path) {
    create_cycle_dir(topic, n).unwrap();
    let worklog = dir_for_worklog.join("wl.md");
    fs::write(&worklog, "trail\n").unwrap();
    let empty: Vec<String> = Vec::new();
    let args = FinishCycleArgs {
        next_decision: "decide",
        artifacts: &empty,
        roadmap_refs: &empty,
        worklog_file: &worklog,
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
    finalize_cycle(&topic, 0, dir.path());
    // Tag intentionally omitted → orphan.
    let v = check_orphan_cycles(&topic, &repo).expect_err("orphan must surface");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::OrphanCycleDir);
}

// --- check_branch_alignment -------------------------------------------------

#[test]
fn validate_checks_branch_alignment_skips_when_no_repo() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    // No git repo at `dir.path()` — `check_branch_alignment` must
    // treat that as best-effort skip and return Ok.
    assert!(check_branch_alignment(&topic, dir.path()).is_ok());
}

#[test]
fn validate_checks_branch_alignment_flags_wrong_branch() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    // Post-amendment-A1 `check_branch_alignment` opens `project_root`
    // directly and asserts HEAD is on `refs/heads/topic/<slug>`. To
    // exercise the misalignment branch, init a real repo at the
    // project root, make one commit so HEAD resolves to a branch, and
    // leave that branch named anything other than `topic/alpha`. The
    // pre-A1 fixture (which planted a fake worktree at
    // `.wkas/worktrees/alpha/`) no longer matches the production
    // surface — runtime worktrees are out of `wkas`'s scope.
    let repo = init_repo(dir.path());
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    // Default branch is `main` or `master`; in either case it is NOT
    // `topic/alpha`, so the alignment check must fail.

    let v = check_branch_alignment(&topic, dir.path())
        .expect_err("HEAD on wrong branch must surface BranchMisaligned");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, ViolationCode::BranchMisaligned);
}

// --- check_cycle_immutability -----------------------------------------------

#[test]
fn validate_checks_cycle_immutability_passes_for_clean_cycle() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    finalize_cycle(&topic, 0, dir.path());
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let hash = wkas::cycles::compute_cycle_dir_hash(&cycle_dir).unwrap();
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
    wkas::git_ops::tag_cycle(&repo, &topic.slug, 0, oid).unwrap();

    assert!(check_cycle_immutability(&topic, &repo).is_ok());
}

#[test]
fn validate_checks_cycle_immutability_flags_drift() {
    let dir = tempdir().unwrap();
    let topic = scaffold_topic(dir.path(), "alpha");
    let repo = init_repo(dir.path());
    finalize_cycle(&topic, 0, dir.path());
    let cycle_dir = topic.cycles_dir.join("cycle-000");
    let hash = wkas::cycles::compute_cycle_dir_hash(&cycle_dir).unwrap();
    store_cycle_hash(&repo, &topic.slug, 0, &hash).unwrap();
    let sig = repo.signature().unwrap();
    let tree_oid = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    wkas::git_ops::tag_cycle(&repo, &topic.slug, 0, oid).unwrap();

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
