//! Integration tests for `git_ops` cycle tags (Step 3).
//!
//! Verifies lightweight-tag creation, enumeration, and the
//! `AlreadyExists`-style refusal on idempotent retry.

use std::fs;
use std::path::Path;

use git2::{Oid, Repository};
use tempfile::tempdir;
use umbod::git_ops::{cycle_tag_name, list_cycle_tags, tag_cycle, GitOpsError};

/// Create a repo with one commit; return `(repo, head_commit_oid)`.
fn init_repo_with_commit(dir: &Path) -> (Repository, Oid) {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    let oid = {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap()
    };
    (repo, oid)
}

/// Create a follow-up commit on top of `parent_oid`. Returns its OID.
fn add_commit(repo: &Repository, parent_oid: Oid, msg: &str, file: &str, body: &[u8]) -> Oid {
    let workdir = repo.workdir().unwrap().to_owned();
    fs::write(workdir.join(file), body).unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new(file)).unwrap();
    idx.write().unwrap();
    let tree_oid = idx.write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    let parent = repo.find_commit(parent_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[&parent]).unwrap()
}

#[test]
fn git_tags_name_format() {
    assert_eq!(cycle_tag_name("foo", 1), "cycle/foo/001");
    assert_eq!(cycle_tag_name("multi-word-slug", 12), "cycle/multi-word-slug/012");
    assert_eq!(cycle_tag_name("x", 999), "cycle/x/999");
}

#[test]
fn git_tags_create_lightweight_tag_at_head() {
    let dir = tempdir().unwrap();
    let (repo, head) = init_repo_with_commit(dir.path());

    tag_cycle(&repo, "topic-a", 1, head).unwrap();

    let r = repo.find_reference("refs/tags/cycle/topic-a/001").unwrap();
    // Lightweight tag refs target a commit OID directly.
    assert_eq!(r.target(), Some(head));
}

#[test]
fn git_tags_refuses_duplicate_creation() {
    let dir = tempdir().unwrap();
    let (repo, head) = init_repo_with_commit(dir.path());

    tag_cycle(&repo, "topic-b", 1, head).unwrap();
    let err = tag_cycle(&repo, "topic-b", 1, head).unwrap_err();
    assert!(matches!(err, GitOpsError::Invalid(_)), "got: {err:?}");
}

#[test]
fn git_tags_list_returns_all_cycle_tags_for_slug() {
    let dir = tempdir().unwrap();
    let (repo, c1) = init_repo_with_commit(dir.path());
    let c2 = add_commit(&repo, c1, "second", "B", b"b\n");
    let c3 = add_commit(&repo, c2, "third", "C", b"c\n");

    tag_cycle(&repo, "alpha", 1, c1).unwrap();
    tag_cycle(&repo, "alpha", 2, c2).unwrap();
    tag_cycle(&repo, "alpha", 3, c3).unwrap();
    // A different slug must not show up in alpha's listing.
    tag_cycle(&repo, "beta", 1, c1).unwrap();

    let mut tags = list_cycle_tags(&repo, "alpha").unwrap();
    tags.sort_by_key(|(n, _)| *n);
    assert_eq!(tags.len(), 3);
    assert_eq!(tags[0], (1, c1));
    assert_eq!(tags[1], (2, c2));
    assert_eq!(tags[2], (3, c3));
}

#[test]
fn git_tags_list_empty_when_no_tags() {
    let dir = tempdir().unwrap();
    let (repo, _head) = init_repo_with_commit(dir.path());
    let tags = list_cycle_tags(&repo, "no-such-slug").unwrap();
    assert!(tags.is_empty());
}

#[test]
fn git_tags_list_skips_unrelated_tags() {
    let dir = tempdir().unwrap();
    let (repo, head) = init_repo_with_commit(dir.path());

    // A non-umbod tag should not be enumerated.
    let object = repo.find_object(head, Some(git2::ObjectType::Commit)).unwrap();
    repo.tag_lightweight("v1.0.0", &object, false).unwrap();
    tag_cycle(&repo, "topic-c", 1, head).unwrap();

    let tags = list_cycle_tags(&repo, "topic-c").unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0], (1, head));
}

#[test]
fn git_tags_replay_checkout_succeeds() {
    let dir = tempdir().unwrap();
    let (repo, c1) = init_repo_with_commit(dir.path());
    let c2 = add_commit(&repo, c1, "cycle-1 work", "WORK.md", b"work\n");
    tag_cycle(&repo, "replay", 1, c2).unwrap();

    // Replay invariant: the tag must resolve to the exact OID we tagged.
    let r = repo.find_reference("refs/tags/cycle/replay/001").unwrap();
    let resolved = r.peel(git2::ObjectType::Commit).unwrap().id();
    assert_eq!(resolved, c2);
}
