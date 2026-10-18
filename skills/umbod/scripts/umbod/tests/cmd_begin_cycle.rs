//! Integration tests for `umbod begin-cycle` (Step 2 of cmd-llm-cycle).
//!
//! Each test plants a synthetic project under `tempdir()` with a
//! `__threads__/<slug>/` topic scaffold and exercises
//! [`run_begin_cycle`] directly. We avoid binary spawning so the test
//! can assert on the structured outcome without parsing stdout.

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::cycles::{
    create_cycle_dir, cycle_dir_name, cycle_dir_path, latest_cycle, next_cycle_number,
    render_worklog_template,
};
use umbod::git_ops::{snapshot_ref_name, tag_cycle};
use umbod::state::{parse_status, TopicState};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

/// NOT moved to `tests/common`: byte-identical to `cmd_show.rs`'s copy
/// (leaves the scaffold uncommitted), but the wider `scaffold_topic_*`
/// family has 3+ incompatible signatures across the suite, so the
/// family as a whole stays put — see `cmd_show.rs` for the full
/// rationale.
fn scaffold_topic_in_main(main_root: &Path, slug: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: per-cycle\n\
         stall_threshold: 3\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

/// Create branch `topic/<slug>` from current HEAD and switch HEAD onto it.
///
/// Puts HEAD on `topic/<slug>` so happy-path tests start where a
/// mid-cycle agent would. Every test that exercises a path which requires
/// HEAD to already be on the topic branch must invoke this helper after
/// scaffolding.
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite; this file's copy stays
/// put with them — see `cmd_pi_branch_alignment.rs`'s copy for the
/// other two shapes.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    let branch_ref = format!("refs/heads/{branch_name}");
    repo.set_head(&branch_ref).unwrap();
}

// --- happy path -------------------------------------------------------------

#[test]
fn cmd_begin_cycle_creates_cycle_zero_for_first_cycle_topic() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0));
    assert!(cycle_dir_path(&topic, 0).is_dir());
}

#[test]
fn cmd_begin_cycle_increments_cycle_number_after_finalized_prior() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle on cycle 1 must succeed");

    assert_eq!(next_cycle_number(&topic).unwrap(), 2);
}

#[test]
fn cmd_begin_cycle_writes_pi_snapshot_ref() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    let ref_name = snapshot_ref_name("alpha", 0);
    repo.find_reference(&ref_name)
        .expect("snapshot ref must exist after begin-cycle");
}

// --- orphan refusal ---------------------------------------------------------

#[test]
fn cmd_begin_cycle_refuses_on_orphan_without_flags() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    // Plant cycle 0 on disk but never tag it → orphan.
    create_cycle_dir(&topic, 0).unwrap();
    checkout_topic_branch(&repo, "alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let msg = err.to_string();
    // STRENGTHENED (v0.11.0 messaging rule): the refusal states the open
    // cycle's git facts and names no flag or command as a remedy.
    assert!(
        msg.contains("cycle-000 is open")
            && msg.contains("no close commit")
            && msg.contains("no tag cycle/alpha/000"),
        "expected a fact-only open-cycle diagnostic, got: {msg}"
    );
    assert!(
        !msg.contains("--resume") && !msg.contains("--abort-prior") && !msg.contains("orphan"),
        "refusal must not prescribe a flag; got: {msg}"
    );
    common::expect_refused(&err);
}

#[test]
fn cmd_begin_cycle_resume_takes_ownership_of_orphan() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let orphan_dir = create_cycle_dir(&topic, 0).unwrap();
    fs::write(orphan_dir.join("scratch.md"), "partial work\n").unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", true, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle --resume must succeed");

    // The orphan dir must still exist with its scratch contents.
    assert!(orphan_dir.is_dir());
    assert!(orphan_dir.join("scratch.md").is_file());
    assert_eq!(latest_cycle(&topic).unwrap(), Some(0));
}

#[test]
fn cmd_begin_cycle_abort_prior_discards_orphan_and_starts_fresh() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let orphan_dir = create_cycle_dir(&topic, 0).unwrap();
    fs::write(orphan_dir.join("scratch.md"), "doomed work\n").unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, true, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle --abort-prior must succeed");

    // Orphan scratch was wiped; the cycle-000 dir exists fresh after
    // --abort-prior + re-create with the same number (0 was discarded).
    assert!(orphan_dir.is_dir());
    assert!(
        !orphan_dir.join("scratch.md").exists(),
        "scratch from orphan must be discarded"
    );
    assert!(cycle_dir_path(&topic, 0).is_dir());
}

#[test]
fn cmd_begin_cycle_rejects_resume_and_abort_prior_together() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    let err = run_begin_cycle(dir.path(), "alpha", true, true, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("mutually exclusive"),
        "got: {}",
        err
    );
}

// --- topic missing ----------------------------------------------------------

#[test]
fn cmd_begin_cycle_topic_not_found_errors() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    let err = run_begin_cycle(dir.path(), "ghost", false, false, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(err.to_string().contains("ghost"));
}

// --- paused: the fresh-cycle gate refuses ----------------------------------
// `begin-cycle` starts a cycle only from `active` / `pi-reviewed` (the same
// eligibility `umbod next` applies). The per-state matrix lives in
// `tests/begin_gates.rs`; this keeps the original paused fixture as the
// inverted pin.
#[test]
fn cmd_begin_cycle_refuses_paused_topic() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    // Manually flip the topic to paused.
    let path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let content = fs::read_to_string(&path).unwrap();
    let modified = content.replace("state: active", "state: paused");
    fs::write(&path, &modified).unwrap();
    checkout_topic_branch(&repo, "alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect_err("begin-cycle must refuse a paused topic");
    common::expect_refused(&err);
    assert!(err.to_string().contains("paused"), "got: {err}");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    assert_eq!(topic.status.state, TopicState::Paused);
    assert_eq!(latest_cycle(&topic).unwrap(), None, "no cycle may be created");
    assert_eq!(fs::read_to_string(&path).unwrap(), modified, "STATUS.md must be unchanged");
}

#[test]
fn cmd_begin_cycle_consumes_pi_reviewed_to_active() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    // PI acked → topic sits in `pi-reviewed` (wake-eligible). Beginning a
    // cycle is where the LLM incorporates the PI input, so begin-cycle must
    // consume the state back to `active`.
    let path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let content = fs::read_to_string(&path).unwrap();
    fs::write(&path, content.replace("state: active", "state: pi-reviewed")).unwrap();
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    let after = fs::read_to_string(&path).unwrap();
    assert!(
        after.contains("state: active"),
        "begin-cycle must consume pi-reviewed → active; STATUS is:\n{after}"
    );
}

#[test]
fn cmd_begin_cycle_leaves_active_state_unchanged() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).expect("begin-cycle");

    let path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let after = fs::read_to_string(&path).unwrap();
    assert!(
        after.contains("state: active"),
        "begin-cycle on an active topic must leave state active; STATUS is:\n{after}"
    );
}

// --- auto-checkout behaviour (replaces former hard refusal) -----------------

#[test]
fn cmd_begin_cycle_auto_checks_out_topic_branch() {
    // HEAD starts on `main`; `topic/alpha` exists but HEAD is not on it.
    // begin-cycle must check it out automatically and succeed.
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Create `topic/alpha` without switching HEAD to it.
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic/alpha", &head_commit, false).unwrap();
    }
    // HEAD remains on `main`.
    let head_before = repo.head().unwrap().shorthand().map(str::to_owned).unwrap();
    assert_eq!(head_before, "main");

    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must auto-checkout topic/alpha and succeed");

    // HEAD must now be on `topic/alpha`.
    let head_after = repo.head().unwrap().shorthand().map(str::to_owned).unwrap();
    assert_eq!(
        head_after, "topic/alpha",
        "HEAD must be on topic/alpha after auto-checkout"
    );
}

#[test]
fn cmd_begin_cycle_refuses_dirty_tree_on_auto_checkout() {
    // HEAD on `main`, `topic/alpha` exists, but there is an uncommitted
    // tracked change — begin-cycle must refuse with E_REFUSED naming the
    // dirty state.
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Create `topic/alpha` without switching HEAD.
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic/alpha", &head_commit, false).unwrap();
    }

    // Dirty the tracked tree: modify README.md (which was committed at init).
    fs::write(dir.path().join("README.md"), "dirty\n").unwrap();

    let err = run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap_err();

    // Walk the anyhow chain looking for UmbodError::Refused.
    let is_refused = err
        .chain()
        .any(|e| e.downcast_ref::<umbod::ux::error::UmbodError>()
            .map(|w| matches!(w, umbod::ux::error::UmbodError::Refused(_)))
            .unwrap_or(false));
    assert!(
        is_refused,
        "expected UmbodError::Refused on dirty tree; got: {err}"
    );
    let msg = err.to_string();
    assert!(
        msg.to_lowercase().contains("uncommitted") || msg.to_lowercase().contains("dirty"),
        "diagnostic must mention uncommitted/dirty state; got: {msg}"
    );
}

#[test]
fn cmd_begin_cycle_auto_checkout_preserves_untracked() {
    // An untracked scratch file present on `main` must survive the
    // auto-checkout (safe checkout policy).
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Create `topic/alpha` without switching HEAD.
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic/alpha", &head_commit, false).unwrap();
    }

    // Drop an untracked scratch file.
    let scratch = dir.path().join("scratch_untracked.txt");
    fs::write(&scratch, "untracked content\n").unwrap();

    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed with untracked file present");

    assert!(
        scratch.exists(),
        "untracked file must survive the auto-checkout"
    );
}

#[test]
fn cmd_begin_cycle_auto_checkout_then_merges_pi_activity() {
    // A PI artefact is committed on `main` AFTER `topic/alpha` was cut.
    // HEAD is left on `main`. begin-cycle must: auto-checkout topic/alpha,
    // then the existing merge sync fast-forwards it, so the PI content
    // is present in the working tree at the end.
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");

    // Create `topic/alpha` at the post-scaffold main tip.
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic/alpha", &head_commit, false).unwrap();
    }
    // HEAD stays on `main`. Add a PI artefact commit AFTER the topic branch.
    commit_one_file(
        dir.path(),
        "__threads__/alpha/INBOX.md",
        "PI activity after branch point\n",
        "test: PI activity on main after topic cut",
    );

    // HEAD is still on `main` — begin-cycle should auto-checkout topic,
    // then the merge sync brings the PI commit onto the topic worktree.
    let head_before = repo.head().unwrap().shorthand().map(str::to_owned).unwrap();
    assert_eq!(head_before, "main");

    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must auto-checkout and merge PI activity");

    // HEAD must now be on `topic/alpha`.
    let head_after = repo.head().unwrap().shorthand().map(str::to_owned).unwrap();
    assert_eq!(head_after, "topic/alpha");

    // The PI artefact from main must be visible in the working tree.
    let inbox = fs::read_to_string(dir.path().join("__threads__/alpha/INBOX.md"))
        .expect("INBOX.md must exist after begin-cycle sync");
    assert!(
        inbox.contains("PI activity after branch point"),
        "PI activity must be present on topic worktree after auto-checkout + merge; got: {inbox}"
    );
}

#[test]
fn cmd_begin_cycle_succeeds_on_topic_branch() {
    // Mirrors `cmd_begin_cycle_creates_cycle_zero_for_first_cycle_topic`
    // but is named to make the precondition's happy-path explicit so a
    // future regression on branch handling fails with a focused name.
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed when HEAD is on topic/<slug>");
}

// --- cycle-boundary sync (main → topic) -------------------------------------
//
// The Step 2 leaf wires `merge_no_ff(repo, "main", topic, ff=true)` between
// the branch precondition and the orphan probe. These three tests pin the
// three legs of that contract: propagation, no-op, and refuse-on-conflict.

/// Stage every untracked + modified file and commit on the current HEAD.
/// Mirrors what `umbod init` does in production for fixture setup.
fn commit_workdir_for_sync(main_root: &Path, summary: &str) {
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .expect("add_all");
    idx.write().expect("write index");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .expect("commit");
}

/// Commit a single file `rel` with `bytes` on the currently-checked-out
/// branch — narrower than `commit_workdir_for_sync` for fixtures that
/// only want one new path each step.
fn commit_one_file(main_root: &Path, rel: &str, bytes: &str, summary: &str) {
    let p = main_root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&p, bytes).unwrap();
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_path(Path::new(rel)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .unwrap();
}

#[test]
fn begin_cycle_propagates_main_pi_activity_to_topic() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    // Commit the scaffold on main so the topic branch can later be
    // created from a known main tip.
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");

    // Branch topic/alpha at the post-scaffold main tip BEFORE the new
    // PI activity. This is the realistic "topic was created last cycle,
    // PI committed afterwards" setup.
    checkout_topic_branch(&repo, "alpha");

    // Move back to main and commit a fresh PI artefact.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_one_file(
        dir.path(),
        "__threads__/alpha/INBOX.md",
        "PI activity since last cycle\n",
        "test: PI activity on main",
    );
    let main_tip = repo
        .find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();

    // Switch back to topic/alpha and run begin-cycle. The sync step
    // should fast-forward topic/alpha to main's tip.
    repo.set_head("refs/heads/topic/alpha").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed when main is strictly ahead of topic");

    // The PI artefact on main is now reachable from topic/alpha.
    let topic_tip = repo
        .find_reference("refs/heads/topic/alpha")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    // Either fast-forward (topic == main pre cycle-zero dir commit) or
    // merge-commit shape. Either way, main_tip must be an ancestor.
    let topic_descends = topic_tip == main_tip
        || repo
            .graph_descendant_of(topic_tip, main_tip)
            .unwrap_or(false);
    assert!(
        topic_descends,
        "topic/alpha tip {topic_tip} must reach main tip {main_tip}",
    );

    // Inbox.md content (PI activity) is visible in the topic worktree.
    let inbox_after = fs::read_to_string(dir.path().join("__threads__/alpha/INBOX.md"))
        .expect("inbox must exist after begin-cycle sync");
    assert!(
        inbox_after.contains("PI activity since last cycle"),
        "expected PI activity to land on topic worktree; got: {inbox_after}",
    );
}

#[test]
fn begin_cycle_is_noop_when_main_unchanged() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");
    checkout_topic_branch(&repo, "alpha");

    // Capture main tip BEFORE the call.
    let main_tip_before = repo
        .find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    let topic_tip_before = repo
        .find_reference("refs/heads/topic/alpha")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(main_tip_before, topic_tip_before);

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed when main is unchanged");

    // The sync step must have been a no-op: no new *merge* commit was
    // synthesised on topic/alpha. `topic/alpha`'s tip does still advance
    // by exactly one commit — the fresh-cycle WORKLOG-template commit
    // begin-cycle always makes (see `commit_paths` in
    // `begin_cycle.rs`) — so assert that shape precisely instead of
    // requiring byte-identical tips: a single-parent commit stacked
    // directly on the pre-call tip, not a merge.
    let topic_tip_after = repo
        .find_reference("refs/heads/topic/alpha")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_ne!(
        topic_tip_after, topic_tip_before,
        "begin-cycle must still commit the fresh-cycle WORKLOG template on top of the prior tip",
    );
    let after_commit = repo.find_commit(topic_tip_after).unwrap();
    assert_eq!(
        after_commit.parent_count(),
        1,
        "begin-cycle must not synthesise a merge commit when main is unchanged",
    );
    assert_eq!(
        after_commit.parent_id(0).unwrap(),
        topic_tip_before,
        "begin-cycle's only new commit must sit directly on the pre-call topic tip",
    );
}

#[test]
fn begin_cycle_refuses_on_merge_conflict() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");

    // Branch topic/alpha and edit INBOX.md one way.
    checkout_topic_branch(&repo, "alpha");
    commit_one_file(
        dir.path(),
        "__threads__/alpha/INBOX.md",
        "topic-side edit\n",
        "test: topic edit",
    );

    // Switch to main and edit INBOX.md a different way.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_one_file(
        dir.path(),
        "__threads__/alpha/INBOX.md",
        "main-side edit\n",
        "test: main edit",
    );

    // Switch back to topic/alpha and run begin-cycle — sync must refuse.
    repo.set_head("refs/heads/topic/alpha").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("begin-cycle") && msg.contains("conflicting"),
        "expected conflict diagnostic; got: {msg}",
    );
    assert!(
        msg.contains("INBOX.md"),
        "diagnostic must name conflicting path; got: {msg}",
    );
}

// ---------------------------------------------------------------------------
// Step 2 additions: configurable working branch for cycle merges
// ---------------------------------------------------------------------------

/// Set `umbod.pi.branch` in the repo's local git config.
fn set_pi_branch_for_repo(dir: &std::path::Path, branch: &str) {
    let repo = git2::Repository::open(dir).expect("open repo for config");
    repo.config()
        .expect("config")
        .set_str("umbod.pi.branch", branch)
        .expect("set umbod.pi.branch");
}

/// With `umbod.pi.branch = dev`, `begin-cycle` syncs FROM `dev` (not `main`)
/// into `topic/<slug>`.
///
/// Setup:
/// 1. Repo with initial commit. `umbod.pi.branch = dev`.
/// 2. Scaffold topic on `main`, commit. Create both `dev` and `topic/alpha`
///    from the same tip.
/// 3. Advance `dev` with a new PI artefact commit AFTER the topic branch
///    was cut.
/// 4. Switch HEAD to `topic/alpha` and run `begin-cycle`.
///
/// Assert: `topic/alpha`'s tip is a descendant of `dev`'s tip (the PI
/// artefact landed on the topic branch via the sync step, not from `main`).
#[test]
fn begin_cycle_syncs_from_configured_branch() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");

    // Configure working branch to `dev` and create the `dev` branch at the
    // current `main` tip (same state as `main` right now).
    set_pi_branch_for_repo(dir.path(), "dev");
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("dev", &head_commit, false).unwrap();
    }

    // Create `topic/alpha` from the current tip (same as `main` and `dev`).
    checkout_topic_branch(&repo, "alpha");

    // Switch HEAD to `dev` and commit a new PI artefact there.
    repo.set_head("refs/heads/dev").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_one_file(
        dir.path(),
        "__threads__/alpha/INBOX.md",
        "PI activity on dev branch\n",
        "test: PI activity on dev",
    );
    let dev_tip = repo
        .find_reference("refs/heads/dev")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();

    // Switch HEAD back to `topic/alpha` and run begin-cycle.
    repo.set_head("refs/heads/topic/alpha").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    run_begin_cycle(
        dir.path(),
        "alpha",
        false,
        false,
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("begin-cycle must succeed when syncing from configured dev branch");

    // `topic/alpha` must be a descendant of `dev_tip` (the sync step pulled
    // from `dev`, not from `main`).
    let topic_tip = repo
        .find_reference("refs/heads/topic/alpha")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    let topic_descends =
        topic_tip == dev_tip || repo.graph_descendant_of(topic_tip, dev_tip).unwrap_or(false);
    assert!(
        topic_descends,
        "topic/alpha tip {topic_tip} must be a descendant of dev tip {dev_tip} \
         (begin-cycle must sync from the configured working branch, not main)",
    );

    // The PI artefact from `dev` is visible in the working tree.
    let inbox_after =
        std::fs::read_to_string(dir.path().join("__threads__/alpha/INBOX.md"))
            .expect("inbox must exist after begin-cycle sync");
    assert!(
        inbox_after.contains("PI activity on dev branch"),
        "expected dev PI activity in topic worktree; got: {inbox_after}",
    );
}

// --- durable pi-reviewed → active flip --------------------------------------

/// Stage and commit `STATUS.md` for `slug` on the current HEAD (expected to
/// be `topic/<slug>` after [`checkout_topic_branch`]).
///
/// Used to plant a topic whose `pi-reviewed` state is durably committed on
/// the topic branch, so a subsequent `git checkout -- STATUS.md` has a
/// baseline to revert to.
fn commit_status_on_topic_branch(repo: &Repository, main_root: &Path, slug: &str, summary: &str) {
    let rel = format!("__threads__/{slug}/STATUS.md");
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new(&rel)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &[&parent])
        .unwrap();
    let _ = main_root;
}

#[test]
fn begin_cycle_commits_pi_reviewed_flip() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    // Commit STATUS as `pi-reviewed` on the topic branch so it has a
    // durable baseline that `git checkout -- STATUS.md` could revert to.
    let status_path = dir.path().join("__threads__/alpha/STATUS.md");
    let content = fs::read_to_string(&status_path).unwrap();
    fs::write(&status_path, content.replace("state: active", "state: pi-reviewed")).unwrap();
    commit_status_on_topic_branch(&repo, dir.path(), "alpha", "chore(alpha): mark pi-reviewed");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    // (a) working tree is clean afterward. Tracked-only: this fixture
    // never plants a `.gitignore`, so `.umbod/` (written by
    // `reset_stall_counter`) is genuinely untracked here — the
    // untracked-inclusive form would flag it for a reason unrelated to
    // this test's invariant.
    common::assert_repo_clean_tracked(&repo, "begin_cycle_commits_pi_reviewed_flip");

    // (b) HEAD commit message is the expected chore commit.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(
        head_commit.message().unwrap().trim(),
        "chore(alpha): consume pi-reviewed",
        "begin-cycle must commit the pi-reviewed flip with the canonical message"
    );

    // (c) committed STATUS parses to `state: active`.
    let (fm, _body) = parse_status(&status_path).expect("STATUS.md must parse");
    assert_eq!(
        fm.state,
        TopicState::Active,
        "committed STATUS must reflect the consumed pi-reviewed → active flip"
    );

    // (d) surviving a `git checkout -- STATUS.md`: on-disk STATUS still
    // parses to `active` because the flip was committed, not left dirty.
    std::process::Command::new("git")
        .args(["checkout", "--", "__threads__/alpha/STATUS.md"])
        .current_dir(dir.path())
        .status()
        .expect("git checkout must run");
    let (fm_after_checkout, _body) = parse_status(&status_path).expect("STATUS.md must parse");
    assert_eq!(
        fm_after_checkout.state,
        TopicState::Active,
        "STATUS must remain `active` after `git checkout --` because the flip was \
         committed durably, not left as an uncommitted working-tree edit"
    );
}

#[test]
fn begin_cycle_ignores_unrelated_staged_changes() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Reachability condition — do not drop this. `checkout_branch`
    // (`git_ops.rs`) no-ops and returns *before* its own dirty-tree gate
    // when HEAD is already on the target branch; the gate only fires
    // when HEAD needs to actually move onto `topic/<slug>`. Putting HEAD
    // on `topic/alpha` here, before `draft.md` is even staged, is what
    // makes `begin-cycle`'s branch-alignment step a no-op instead of a
    // refusal — the same shape a steady-state worker hits every cycle.
    // Without this, `begin-cycle` would refuse up front on the dirty
    // tree and this test would pass vacuously against unfixed code too.
    checkout_topic_branch(&repo, "alpha");

    // Commit STATUS as `pi-reviewed` on the topic branch so begin-cycle
    // takes its `consume pi-reviewed` branch and calls `commit_paths` —
    // the function under test — rather than skipping the commit step
    // entirely.
    let status_path = dir.path().join("__threads__/alpha/STATUS.md");
    let content = fs::read_to_string(&status_path).unwrap();
    fs::write(&status_path, content.replace("state: active", "state: pi-reviewed")).unwrap();
    commit_status_on_topic_branch(&repo, dir.path(), "alpha", "chore(alpha): mark pi-reviewed");

    // Stage an unrelated file the worker never named to `umbod`, OUTSIDE
    // `__threads__/`. The begin-cycle commit must not sweep it in.
    let draft_path = dir.path().join("draft.md");
    fs::write(&draft_path, "scratch\n").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("draft.md")).unwrap();
        idx.write().unwrap();
    }

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    let new_head = repo.head().unwrap().peel_to_commit().unwrap().id();

    // `draft.md` must be absent from the new commit's tree AND still
    // staged in the index with its original blob unchanged — a
    // subsequent `git commit` would pick it up.
    common::assert_unrelated_staged_file_untouched(&repo, new_head, "draft.md", b"scratch\n");
}

// --- WORKLOG template (begin-template leaf) ---------------------------------

/// Hand-edit a cycle dir's `WORKLOG.md` to `body` in place.
///
/// Mirrors what an agent does mid-cycle: the file is writable (begin-cycle
/// never seals it), so a plain overwrite is all that is needed.
fn edit_worklog_in_place(cycle_dir: &Path, body: &str) {
    fs::write(cycle_dir.join("WORKLOG.md"), body).unwrap();
}

#[test]
fn begin_cycle_writes_writable_tracked_worklog_template() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let worklog_path = cycle_dir_path(&topic, 0).join("WORKLOG.md");
    assert!(worklog_path.is_file(), "WORKLOG.md must exist after begin-cycle");

    // (a) writable: mode is exactly 0o644, not the 0o444 finish-cycle seals.
    let mode = fs::metadata(&worklog_path).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o644,
        "fresh-cycle WORKLOG.md must be writable at 0o644, got {mode:o}"
    );

    // (b) tracked and clean: `git status` reports nothing outstanding for it.
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true).include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts)).unwrap();
    let worklog_rel = "__threads__/alpha/cycles/cycle-000/WORKLOG.md";
    let is_offender = statuses.iter().any(|e| e.path() == Some(worklog_rel));
    assert!(
        !is_offender,
        "WORKLOG.md must be tracked and clean (committed by begin-cycle), but `git status` \
         reports it as dirty/untracked at `{worklog_rel}`"
    );
}

#[test]
fn begin_cycle_template_carries_slug_and_cycle() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    scaffold_topic_in_main(dir.path(), "bravo");

    // alpha: plain first cycle → cycle-000.
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle alpha must succeed");

    // bravo: seed two prior *tagged* (non-orphan) cycle dirs so the next
    // fresh begin-cycle lands on cycle-002 — exercises the zero-padded
    // substitution at a cycle number where naive `{n}` formatting would
    // diverge from `{n:03}`.
    checkout_topic_branch(&repo, "bravo");
    {
        let bravo = enumerate_topics(dir.path())
            .unwrap()
            .into_iter()
            .find(|t| t.slug == "bravo")
            .unwrap();
        create_cycle_dir(&bravo, 0).unwrap();
        create_cycle_dir(&bravo, 1).unwrap();
        let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();
        tag_cycle(&repo, "bravo", 0, head_oid).unwrap();
        tag_cycle(&repo, "bravo", 1, head_oid).unwrap();
    }
    run_begin_cycle(dir.path(), "bravo", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle bravo must succeed past the seeded non-orphan cycles");

    for (slug, other_slug, cycle_n) in [("alpha", "bravo", 0u32), ("bravo", "alpha", 2u32)] {
        let topic = enumerate_topics(dir.path())
            .unwrap()
            .into_iter()
            .find(|t| t.slug == slug)
            .unwrap();
        let worklog_path = cycle_dir_path(&topic, cycle_n).join("WORKLOG.md");
        let content = fs::read_to_string(&worklog_path)
            .unwrap_or_else(|e| panic!("failed to read `{}`: {e}", worklog_path.display()));
        assert!(
            content.contains(slug),
            "WORKLOG for `{slug}` cycle-{cycle_n:03} must contain its own slug; got:\n{content}"
        );
        let cycle_tag = cycle_dir_name(cycle_n);
        assert!(
            content.contains(&cycle_tag),
            "WORKLOG for `{slug}` must contain `{cycle_tag}`; got:\n{content}"
        );
        assert!(
            !content.contains(other_slug),
            "WORKLOG for `{slug}` must not contain the other topic's slug `{other_slug}`; got:\n{content}"
        );
        assert_eq!(
            content,
            render_worklog_template(slug, cycle_n),
            "WORKLOG content must match the canonical rendered template exactly"
        );
    }
}

// ---------------------------------------------------------------------------
// Exit-code assertions (umbod-v0-9-2-exit-codes / begin_and_abort_cycle_errors)
// ---------------------------------------------------------------------------
//
// These pin the documented UmbodError variant + exit code for each
// begin-cycle failure condition, per the leaf's Step 1. Existing tests
// above assert message content only; these assert the typed contract
// scripts branch on (`docs/cli.md`). Each must FAIL against unfixed code
// (today every one of these sites raises a bare `anyhow!` or discards a
// typed domain error via `?`'s blanket `From<E> for anyhow::Error`, so no
// `UmbodError` is ever in the chain for `expect_*` to find).

/// Remove `rel` from the working tree and commit the deletion on the
/// currently-checked-out branch. Mirrors `commit_one_file`/
/// `commit_workdir_for_sync` above but for a deletion instead of a write.
fn delete_and_commit_file(main_root: &Path, rel: &str, summary: &str) {
    let p = main_root.join(rel);
    fs::remove_file(&p).unwrap();
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.remove_path(Path::new(rel)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &[&parent])
        .unwrap();
}

#[test]
fn cmd_begin_cycle_resume_abort_prior_is_invalid_argument() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let err = run_begin_cycle(dir.path(), "alpha", true, true, OutputMode::Human, &ColorConfig::disabled())
        .unwrap_err();
    common::expect_invalid_argument(&err);
}

#[test]
fn cmd_begin_cycle_unknown_topic_is_not_found() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();

    let err = run_begin_cycle(dir.path(), "ghost", false, false, OutputMode::Human, &ColorConfig::disabled())
        .unwrap_err();
    common::expect_not_found(&err);
}

#[test]
fn cmd_begin_cycle_orphan_without_flags_is_refused() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    checkout_topic_branch(&repo, "alpha");

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .unwrap_err();
    common::expect_refused(&err);
}

/// Simulates a topic whose `STATUS.md` was deleted on the PI branch
/// (`main`) after `topic/alpha` branched off it. `begin-cycle`'s own
/// cycle-boundary sync (`merge_no_ff`) fast-forwards `topic/alpha` to
/// main's tip because main is strictly ahead — and since HEAD sits on
/// `topic/alpha`, the fast-forward's `checkout_head` rewrites the working
/// tree to main's (STATUS.md-less) shape. `begin-cycle`'s own
/// `parse_status` call then hits a genuine `StatusError::Io(NotFound)`,
/// not a hand-authored string — a realistic way to reach the documented
/// "missing STATUS.md" condition without corrupting the topic before
/// `enumerate_topics` even runs (which would fail earlier, at
/// enumeration, not at this site).
#[test]
fn cmd_begin_cycle_missing_status_after_sync_is_not_found() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    commit_workdir_for_sync(dir.path(), "test: scaffold topic alpha");
    checkout_topic_branch(&repo, "alpha");

    // Back to main: delete STATUS.md there and commit the deletion, so
    // main is strictly ahead of topic/alpha.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    delete_and_commit_file(
        dir.path(),
        "__threads__/alpha/STATUS.md",
        "test: delete STATUS.md on main",
    );

    // Back to topic/alpha, which still has STATUS.md (main's deletion
    // commit sits on top of the topic branch's tip and hasn't been
    // synced in yet).
    repo.set_head("refs/heads/topic/alpha").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    assert!(
        dir.path().join("__threads__/alpha/STATUS.md").is_file(),
        "STATUS.md must still be present on topic/alpha before begin-cycle runs"
    );

    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .unwrap_err();
    common::expect_not_found(&err);
}

#[test]
fn begin_cycle_resume_preserves_edited_worklog_and_mode() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    checkout_topic_branch(&repo, "alpha");

    // Begin cycle-000 for real (writes + commits the writable template).
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle must succeed");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    let cycle_dir = cycle_dir_path(&topic, 0);

    // The agent hand-edits WORKLOG.md mid-cycle...
    let distinctive_body = "distinctive continuity notes: 0xC0FFEE\n";
    edit_worklog_in_place(&cycle_dir, distinctive_body);

    // ...then the process crashes: no `finish-cycle` ever runs, so
    // `cycle/alpha/0` is never tagged and cycle-000 is an orphan on the
    // next begin-cycle attempt.
    let err = run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .unwrap_err();
    assert!(
        err.to_string().contains("cycle-000 is open"),
        "expected the untagged, uncommitted cycle-000 to be reported as open, got: {err}"
    );

    // `--resume` takes ownership of the orphan without touching WORKLOG.md.
    run_begin_cycle(dir.path(), "alpha", true, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle --resume must succeed");

    let worklog_path = cycle_dir.join("WORKLOG.md");
    let bytes_after = fs::read(&worklog_path).unwrap();
    assert_eq!(
        bytes_after,
        distinctive_body.as_bytes(),
        "resume must preserve the hand-edited WORKLOG bytes byte-for-byte"
    );

    let mode = fs::metadata(&worklog_path).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o644,
        "resume must not change WORKLOG.md's mode away from writable 0o644, got {mode:o}"
    );
}
