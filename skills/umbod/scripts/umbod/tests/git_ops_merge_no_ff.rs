//! Unit tests for [`umbod::git_ops::merge_no_ff`] (Step 1 of cycle_merge_pair).
//!
//! Each test plants a minimal temp repo with two branches in a known
//! topology (fast-forwardable, divergent-clean, divergent-conflicting,
//! already-merged) and exercises the helper directly. We do NOT spawn
//! `umbod` here — the helper is library-level git plumbing.

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::{checkout_branch, merge_no_ff, CheckoutBlock, MergeOptions, MergeOutcome};

/// Init a fresh repo with a single `main` commit, on branch `main`.
fn init_repo_with_main(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    rename_head_to_main(&repo);
    repo
}

fn rename_head_to_main(repo: &Repository) {
    let current_name: Option<String> = {
        let head = repo.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let mut branch = repo.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
}

/// Create a `topic/foo` branch from current HEAD and switch HEAD onto it.
///
/// Named distinctly from the production [`checkout_branch`] primitive
/// (imported above) that this file now also exercises directly — this
/// helper force-checks-out unconditionally (no dirty-tree gate, no
/// existence check beyond create-if-absent), which the production
/// function deliberately does not do.
fn create_and_switch_branch(repo: &Repository, name: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    if repo
        .find_branch(name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(name, &head_commit, false).unwrap();
    }
    repo.set_head(&format!("refs/heads/{name}")).unwrap();
    // Refresh worktree to the branch tip.
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
}

/// Commit `path` with `bytes` on the currently-checked-out branch.
fn commit_file(repo: &Repository, dir: &Path, path: &str, bytes: &str, summary: &str) {
    let p = dir.join(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&p, bytes).unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new(path)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .unwrap();
}

// ---------------------------------------------------------------------------

#[test]
fn merge_no_ff_ff_only() {
    // Topology: main has 2 commits; topic was branched at the FIRST and
    // never moved. Merging main → topic with `ff_when_possible = true`
    // should fast-forward topic to main's tip.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    // Branch topic/foo at the init commit.
    create_and_switch_branch(&repo, "topic/foo");
    // Move HEAD back to main and add a commit there.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_file(&repo, dir.path(), "from_main.txt", "main-only\n", "main: add file");
    let main_tip = repo
        .find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();

    // Check out topic/foo and merge main into it (ff allowed).
    repo.set_head("refs/heads/topic/foo").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let outcome = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: None,
        },
        &sig,
    )
    .expect("merge_no_ff must not fail outright")
    .expect("must not conflict");
    assert_eq!(outcome, MergeOutcome::FastForwarded);

    // topic/foo now points at main's tip.
    let topic_tip = repo
        .find_reference("refs/heads/topic/foo")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(topic_tip, main_tip);
    // Working tree carries the new file.
    assert!(dir.path().join("from_main.txt").is_file());
}

#[test]
fn merge_no_ff_makes_merge_commit() {
    // Topology: divergent — main has one extra commit, topic has one
    // extra commit on a different file. The merge must produce a
    // 2-parent merge commit on topic without conflict.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    // Topic branches at init, then adds a topic-only file.
    create_and_switch_branch(&repo, "topic/foo");
    commit_file(&repo, dir.path(), "topic_only.txt", "topic\n", "topic: add file");

    // Switch to main and add a different file.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_file(&repo, dir.path(), "main_only.txt", "main\n", "main: add file");

    // Switch back to topic and merge with ff_when_possible = false.
    repo.set_head("refs/heads/topic/foo").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let outcome = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: false,
            commit_message_template: Some("umbod: merge main into topic/foo".to_owned()),
        },
        &sig,
    )
    .expect("must not error outright")
    .expect("must not conflict");
    let oid = match outcome {
        MergeOutcome::MergeCommitMade { oid } => oid,
        other => panic!("expected MergeCommitMade, got {other:?}"),
    };

    // The merge commit has two parents.
    let merge_commit = repo.find_commit(oid).unwrap();
    assert_eq!(merge_commit.parent_count(), 2);

    // topic/foo points at the merge commit.
    let topic_tip = repo
        .find_reference("refs/heads/topic/foo")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(topic_tip, oid);

    // Both files are present in the working tree.
    assert!(dir.path().join("topic_only.txt").is_file());
    assert!(dir.path().join("main_only.txt").is_file());

    // Commit message matches the template.
    assert_eq!(merge_commit.summary(), Some("umbod: merge main into topic/foo"));
}

#[test]
fn merge_no_ff_noop_when_already_merged() {
    // Topology: topic is a *descendant* of main → merging main → topic
    // is a no-op. We branch topic at main's tip and add a topic-only
    // commit, then assert merge_no_ff returns NoOp.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    create_and_switch_branch(&repo, "topic/foo");
    commit_file(&repo, dir.path(), "topic.txt", "topic\n", "topic: add");

    // main is unchanged — its tip is the merge base of itself and topic.
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let outcome = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: None,
        },
        &sig,
    )
    .expect("no error")
    .expect("no conflict");
    assert_eq!(outcome, MergeOutcome::NoOp);
}

#[test]
fn merge_no_ff_conflict_returns_paths() {
    // Topology: both branches edit the SAME file with different
    // contents → libgit2 reports a conflict. The helper must surface
    // the offending path and leave both branches untouched.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    // First plant a file on main so both sides have a common ancestor.
    commit_file(&repo, dir.path(), "shared.txt", "base\n", "main: base shared.txt");

    // Branch topic/foo and edit shared.txt one way.
    create_and_switch_branch(&repo, "topic/foo");
    commit_file(&repo, dir.path(), "shared.txt", "topic side\n", "topic: edit shared");

    // Switch to main and edit shared.txt the other way.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "main side\n", "main: edit shared");

    // Switch to topic and merge main → topic.
    repo.set_head("refs/heads/topic/foo").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
    let topic_tip_before = repo
        .find_reference("refs/heads/topic/foo")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let conflict = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: None,
        },
        &sig,
    )
    .expect("outer Result must not be Err")
    .expect_err("inner Result must be MergeConflict");
    assert_eq!(conflict.paths, vec![PathBuf::from("shared.txt")]);
    assert!(
        conflict.to_string().contains("shared.txt"),
        "Display impl must include the path; got {}",
        conflict
    );

    // topic ref must NOT have moved.
    let topic_tip_after = repo
        .find_reference("refs/heads/topic/foo")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(topic_tip_before, topic_tip_after);
}

// ---------------------------------------------------------------------------
// Regression: merging INTO a branch that is NOT checked out.
// ---------------------------------------------------------------------------
//
// Every test above checks out `into_branch` before merging — exactly the
// shape `merge_no_ff`'s own doc comment calls out as the common case
// (begin-cycle, finish-cycle). Nothing before this leaf exercised the
// other branch of the `head_on_into` guard at `src/git_ops.rs:890-895`
// and `:979-984`: HEAD sitting elsewhere while `into_branch`'s ref still
// advances. That is exactly finish-cycle's topic→PI-branch merge-back
// shape (HEAD stays on `topic/<slug>`, `main`/`dev` advances underneath
// it) — the shape the HEAD-realignment leaf depends on. If a future edit
// made the merge helper only ever move refs when HEAD is already on
// `into_branch`, this test would start failing (the `main` ref would
// stay put and `MergeOutcome::MergeCommitMade` would never fire), which
// is exactly the regression this test pins.

#[test]
fn merge_no_ff_into_branch_not_checked_out() {
    // Topology: divergent-clean, same as `merge_no_ff_makes_merge_commit`,
    // but HEAD stays on `topic/foo` for the merge call instead of being
    // switched back onto it after visiting `main` — i.e. we merge
    // `topic/foo` INTO `main` while HEAD is on `topic/foo` the whole time.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    // Topic branches at init, adds a topic-only file, and HEAD stays here.
    create_and_switch_branch(&repo, "topic/foo");
    commit_file(&repo, dir.path(), "topic_only.txt", "topic\n", "topic: add file");

    // Advance `main` independently via direct ref manipulation — NOT by
    // checking main out (which would move HEAD off topic/foo).
    {
        let main_tip_before = repo
            .find_reference("refs/heads/main")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        // Build main's new tree by hand off its own parent tree plus one
        // new blob (never touching the index or working tree, both of
        // which still reflect topic/foo — the last checkout).
        let base_tree = main_tip_before.tree().unwrap();
        let mut treebuilder = repo.treebuilder(Some(&base_tree)).unwrap();
        let blob = repo.blob(b"main-only\n").unwrap();
        treebuilder.insert("main_only.txt", blob, 0o100_644).unwrap();
        let tree_oid = treebuilder.write().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let new_main_oid = repo
            .commit(None, &sig, &sig, "main: add file", &tree, &[&main_tip_before])
            .unwrap();
        repo.find_reference("refs/heads/main")
            .unwrap()
            .set_target(new_main_oid, "test: advance main without checkout")
            .unwrap();
    }

    // Confirm HEAD is still on topic/foo before the merge call.
    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("topic/foo"),
        "precondition: HEAD must be on topic/foo, not main, before merging"
    );

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let outcome = merge_no_ff(
        &repo,
        "topic/foo",
        "main",
        MergeOptions {
            ff_when_possible: false,
            commit_message_template: Some("umbod: merge topic/foo into main".to_owned()),
        },
        &sig,
    )
    .expect("must not error outright")
    .expect("must not conflict");
    let oid = match outcome {
        MergeOutcome::MergeCommitMade { oid } => oid,
        other => panic!("expected MergeCommitMade, got {other:?}"),
    };

    // `main` ref advanced to the merge commit even though HEAD never
    // pointed at it.
    let main_tip_after = repo
        .find_reference("refs/heads/main")
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    assert_eq!(
        main_tip_after, oid,
        "main must advance to the merge commit regardless of HEAD's position"
    );

    // HEAD must be UNMOVED — still shorthand `topic/foo`.
    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("topic/foo"),
        "HEAD must stay on topic/foo; merge_no_ff must not touch HEAD when \
         into_branch is not checked out"
    );

    // The working tree must also be untouched by the merge (still
    // topic/foo's tree: topic_only.txt present, main_only.txt absent).
    assert!(dir.path().join("topic_only.txt").is_file());
    assert!(
        !dir.path().join("main_only.txt").is_file(),
        "working tree must not pick up main's new file; HEAD never moved off topic/foo"
    );
}

// ---------------------------------------------------------------------------
// Dirty tracked tree with HEAD on `into_branch`.
// ---------------------------------------------------------------------------
//
// When HEAD is on `into_branch`, moving the ref and force-checking-out the
// new tree overwrites any uncommitted tracked edit. `merge_no_ff` must
// refuse (outer `Err`) before it moves the ref, leaving both the file
// bytes and the ref exactly as they were.

/// Resolve `refs/heads/<name>` to its tip OID.
fn branch_tip(repo: &Repository, name: &str) -> git2::Oid {
    repo.find_reference(&format!("refs/heads/{name}"))
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
}

/// Force HEAD and the working tree onto `name`.
fn force_checkout(repo: &Repository, name: &str) {
    repo.set_head(&format!("refs/heads/{name}")).unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();
}

#[test]
fn merge_no_ff_ff_refuses_dirty_tracked_tree() {
    // Fast-forward topology (as `merge_no_ff_ff_only`), except `main`'s new
    // commit edits `README.md` and the working tree holds an uncommitted
    // edit of that same tracked file: the worst case for a force checkout.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());
    create_and_switch_branch(&repo, "topic/foo");
    force_checkout(&repo, "main");
    commit_file(&repo, dir.path(), "README.md", "main edit\n", "main: edit readme");
    force_checkout(&repo, "topic/foo");

    let local_edit = "uncommitted local edit\n";
    fs::write(dir.path().join("README.md"), local_edit).unwrap();
    let topic_before = branch_tip(&repo, "topic/foo");
    let main_before = branch_tip(&repo, "main");

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let result = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: None,
        },
        &sig,
    );
    let err = result.expect_err("a dirty tracked tree with HEAD on `into` must be refused");
    assert!(
        err.to_string().contains("README.md"),
        "the refusal must name the dirty path, got: {err}"
    );

    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        local_edit,
        "the uncommitted edit must survive byte-for-byte"
    );
    assert_eq!(branch_tip(&repo, "topic/foo"), topic_before, "`into` ref must not move");
    assert_eq!(branch_tip(&repo, "main"), main_before, "`from` ref must not move");
    assert_eq!(repo.head().unwrap().shorthand(), Some("topic/foo"));
}

#[test]
fn merge_no_ff_merge_refuses_dirty_tracked_tree() {
    // Divergent-clean topology (as `merge_no_ff_makes_merge_commit`) with an
    // uncommitted edit of a tracked file that `main` also changed.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());
    create_and_switch_branch(&repo, "topic/foo");
    commit_file(&repo, dir.path(), "topic_only.txt", "topic\n", "topic: add file");
    force_checkout(&repo, "main");
    commit_file(&repo, dir.path(), "README.md", "main edit\n", "main: edit readme");
    force_checkout(&repo, "topic/foo");

    let local_edit = "uncommitted local edit\n";
    fs::write(dir.path().join("README.md"), local_edit).unwrap();
    let topic_before = branch_tip(&repo, "topic/foo");
    let main_before = branch_tip(&repo, "main");

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let result = merge_no_ff(
        &repo,
        "main",
        "topic/foo",
        MergeOptions {
            ff_when_possible: false,
            commit_message_template: Some("umbod: merge main into topic/foo".to_owned()),
        },
        &sig,
    );
    let err = result.expect_err("a dirty tracked tree with HEAD on `into` must be refused");
    assert!(
        err.to_string().contains("README.md"),
        "the refusal must name the dirty path, got: {err}"
    );

    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        local_edit,
        "the uncommitted edit must survive byte-for-byte"
    );
    assert_eq!(branch_tip(&repo, "topic/foo"), topic_before, "`into` ref must not move");
    assert_eq!(branch_tip(&repo, "main"), main_before, "`from` ref must not move");
}

// ---------------------------------------------------------------------------
// `checkout_branch` — the four outcomes of the generic safe-checkout
// primitive (`src/git_ops.rs:175-222`).
// ---------------------------------------------------------------------------

#[test]
fn checkout_branch_noop_when_already_on_branch() {
    // HEAD already on `main`; calling checkout_branch(repo, "main") must
    // be an `Ok(Ok(()))` no-op — no ref movement, no checkout side effect
    // beyond what was already true.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());
    let head_before = repo
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();

    let result = checkout_branch(&repo, "main").expect("must not error outright");
    assert_eq!(result, Ok(()), "already-on-branch must be the Ok(Ok(())) no-op");

    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "HEAD must still be on main"
    );
    assert_eq!(
        repo.head().unwrap().peel_to_commit().unwrap().id(),
        head_before,
        "HEAD's target commit must be unchanged by the no-op"
    );
}

#[test]
fn checkout_branch_switches_head_to_target() {
    // HEAD on `main`, `topic/foo` exists and is NOT checked out. Calling
    // checkout_branch(repo, "topic/foo") must actually move HEAD and the
    // working tree.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    // Create topic/foo without switching to it, and give it a
    // distinguishing file so we can assert the working tree moved too.
    {
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("topic/foo", &head_commit, false).unwrap();
    }
    // Commit a topic-only file ON topic/foo, without ever checking it out
    // (direct tree/commit construction, mirroring the not-checked-out
    // helper above) so the working tree assertion below is meaningful.
    {
        let topic_tip_before = repo
            .find_reference("refs/heads/topic/foo")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        let base_tree = topic_tip_before.tree().unwrap();
        let mut treebuilder = repo.treebuilder(Some(&base_tree)).unwrap();
        let blob = repo.blob(b"topic\n").unwrap();
        treebuilder.insert("topic_only.txt", blob, 0o100_644).unwrap();
        let tree_oid = treebuilder.write().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let new_oid = repo
            .commit(None, &sig, &sig, "topic: add file", &tree, &[&topic_tip_before])
            .unwrap();
        repo.find_reference("refs/heads/topic/foo")
            .unwrap()
            .set_target(new_oid, "test: advance topic/foo without checkout")
            .unwrap();
    }

    assert_eq!(repo.head().unwrap().shorthand(), Some("main"));
    assert!(!dir.path().join("topic_only.txt").exists());

    let result = checkout_branch(&repo, "topic/foo").expect("must not error outright");
    assert_eq!(result, Ok(()), "happy-path checkout must return Ok(Ok(()))");

    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("topic/foo"),
        "HEAD must move to topic/foo"
    );
    assert!(
        dir.path().join("topic_only.txt").is_file(),
        "working tree must reflect topic/foo's tree after the checkout"
    );
}

#[test]
fn checkout_branch_blocks_on_dirty_tracked_tree() {
    // HEAD on `main`, `topic/foo` exists, but the tracked README.md has
    // an uncommitted modification. checkout_branch must refuse with
    // `CheckoutBlock::DirtyTree` and leave HEAD untouched.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());
    create_and_switch_branch(&repo, "topic/foo");
    // Switch back to main so the checkout target below is a real move.
    repo.set_head("refs/heads/main").unwrap();
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).unwrap();

    // Dirty the tracked README.md WITHOUT committing.
    fs::write(dir.path().join("README.md"), "uncommitted edit\n").unwrap();

    let result = checkout_branch(&repo, "topic/foo").expect("must not error outright");
    assert_eq!(
        result,
        Err(CheckoutBlock::DirtyTree),
        "a tracked, uncommitted modification must block the checkout"
    );

    // HEAD must be unmoved.
    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "HEAD must stay on main when the dirty-tree gate blocks the checkout"
    );
    // The dirty content must survive untouched (safe checkout never ran).
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "uncommitted edit\n"
    );
}

#[test]
fn checkout_branch_blocks_on_missing_branch() {
    // HEAD on `main`, clean tree, target branch does not exist at all.
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main(dir.path());

    let result = checkout_branch(&repo, "topic/does-not-exist").expect("must not error outright");
    assert_eq!(
        result,
        Err(CheckoutBlock::BranchMissing),
        "a nonexistent branch name must block the checkout"
    );

    assert_eq!(
        repo.head().unwrap().shorthand(),
        Some("main"),
        "HEAD must stay on main when the branch is missing"
    );
}
