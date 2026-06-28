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
use umbod::git_ops::{merge_no_ff, MergeOptions, MergeOutcome};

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
fn checkout_branch(repo: &Repository, name: &str) {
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
    checkout_branch(&repo, "topic/foo");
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
    checkout_branch(&repo, "topic/foo");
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

    checkout_branch(&repo, "topic/foo");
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
    checkout_branch(&repo, "topic/foo");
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
