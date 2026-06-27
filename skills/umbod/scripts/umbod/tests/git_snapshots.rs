//! Integration tests for `git_ops` snapshot refs (Step 2).
//!
//! Verifies round-trip of `write_pi_snapshot` / `read_pi_snapshot`,
//! the textual diff between two snapshots, and the `GitSnapshotLoader`
//! impl of `SnapshotLoader`.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::git_ops::{
    diff_pi_snapshot, read_pi_snapshot, snapshot_ref_name, write_pi_snapshot_compat as write_pi_snapshot,
    GitSnapshotLoader,
};
use umbod::state::SnapshotLoader;

fn init_repo_with_commit(dir: &Path) -> Repository {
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
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }
    repo
}

fn pi_payload<'a>(intent: &'a [u8], inbox: &'a [u8], questions: &'a [u8], status: &'a [u8])
    -> Vec<(&'a Path, Vec<u8>)>
{
    vec![
        (Path::new("INTENT.md"), intent.to_vec()),
        (Path::new("INBOX.md"), inbox.to_vec()),
        (Path::new("QUESTIONS.md"), questions.to_vec()),
        (Path::new("STATUS.md"), status.to_vec()),
    ]
}

#[test]
fn git_snapshots_ref_name_format() {
    assert_eq!(snapshot_ref_name("foo", 1), "refs/umbod/snapshots/foo/001");
    assert_eq!(snapshot_ref_name("bar", 42), "refs/umbod/snapshots/bar/042");
    assert_eq!(snapshot_ref_name("x", 999), "refs/umbod/snapshots/x/999");
}

#[test]
fn git_snapshots_round_trip_pi_files() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    let payload = pi_payload(b"intent v1", b"inbox v1", b"q v1", b"status v1");
    let oid = write_pi_snapshot(&repo, "topic-a", 1, &payload).unwrap();
    assert!(!oid.is_zero());

    let read_back = read_pi_snapshot(&repo, "topic-a", 1).unwrap();
    // Assert we got all four files back with the right bytes.
    let lookup = |name: &str| -> Option<Vec<u8>> {
        read_back
            .iter()
            .find(|(p, _)| p.file_name().and_then(|os| os.to_str()) == Some(name))
            .map(|(_, b)| b.clone())
    };
    assert_eq!(lookup("INTENT.md"), Some(b"intent v1".to_vec()));
    assert_eq!(lookup("INBOX.md"), Some(b"inbox v1".to_vec()));
    assert_eq!(lookup("QUESTIONS.md"), Some(b"q v1".to_vec()));
    assert_eq!(lookup("STATUS.md"), Some(b"status v1".to_vec()));
}

#[test]
fn git_snapshots_overwrite_ref_with_new_content() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    let v1 = pi_payload(b"intent v1", b"i", b"q", b"s");
    write_pi_snapshot(&repo, "t", 1, &v1).unwrap();
    let v2 = pi_payload(b"intent v2", b"i", b"q", b"s");
    write_pi_snapshot(&repo, "t", 1, &v2).unwrap();

    let read_back = read_pi_snapshot(&repo, "t", 1).unwrap();
    let intent = read_back
        .iter()
        .find(|(p, _)| p.file_name().and_then(|os| os.to_str()) == Some("INTENT.md"))
        .map(|(_, b)| b.clone())
        .unwrap();
    assert_eq!(intent, b"intent v2");
}

#[test]
fn git_snapshots_read_missing_ref_errors() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());
    let err = read_pi_snapshot(&repo, "never-written", 1).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("git error") || msg.contains("not found"), "got: {msg}");
}

#[test]
fn git_snapshots_diff_between_two_cycles() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    let v1 = pi_payload(b"intent v1", b"inbox", b"q", b"status");
    let v2 = pi_payload(b"intent v2", b"inbox", b"q", b"status");
    write_pi_snapshot(&repo, "t", 1, &v1).unwrap();
    write_pi_snapshot(&repo, "t", 2, &v2).unwrap();

    let diff = diff_pi_snapshot(&repo, "t", 1, Some(2)).unwrap();
    assert_eq!(diff.entries.len(), 1, "only INTENT.md should differ");
    let entry = &diff.entries[0];
    assert_eq!(entry.path.file_name().unwrap().to_str().unwrap(), "INTENT.md");
    assert_eq!(entry.from_bytes, b"intent v1");
    assert_eq!(entry.to_bytes, b"intent v2");
}

#[test]
fn git_snapshots_diff_no_changes_yields_empty() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    let v = pi_payload(b"intent", b"inbox", b"q", b"status");
    write_pi_snapshot(&repo, "t", 1, &v).unwrap();
    write_pi_snapshot(&repo, "t", 2, &v).unwrap();

    let diff = diff_pi_snapshot(&repo, "t", 1, Some(2)).unwrap();
    assert!(diff.entries.is_empty(), "got: {:?}", diff.entries);
}

#[test]
fn git_snapshots_diff_against_current_workdir() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    // Snapshot v1.
    let v1 = pi_payload(b"intent v1", b"inbox", b"q", b"status");
    write_pi_snapshot(&repo, "t", 1, &v1).unwrap();

    // Plant a "live" topic dir at __threads__/t/ with revised INTENT.md.
    let topic_root = dir.path().join("__threads__").join("t");
    fs::create_dir_all(&topic_root).unwrap();
    fs::write(topic_root.join("INTENT.md"), b"intent v2-live").unwrap();
    fs::write(topic_root.join("INBOX.md"), b"inbox").unwrap();
    fs::write(topic_root.join("QUESTIONS.md"), b"q").unwrap();
    fs::write(topic_root.join("STATUS.md"), b"status").unwrap();

    let diff = diff_pi_snapshot(&repo, "t", 1, None).unwrap();
    assert_eq!(diff.entries.len(), 1);
    assert_eq!(diff.entries[0].from_bytes, b"intent v1");
    assert_eq!(diff.entries[0].to_bytes, b"intent v2-live");
}

#[test]
fn git_snapshots_loader_trait_impl_round_trips() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());

    let v = pi_payload(b"intent", b"inbox", b"questions", b"status");
    write_pi_snapshot(&repo, "topic-z", 3, &v).unwrap();

    let loader = GitSnapshotLoader::new(&repo);
    let map = loader.load_snapshot("topic-z", 3).unwrap();
    assert_eq!(map.get("INTENT.md").map(Vec::as_slice), Some(b"intent".as_slice()));
    assert_eq!(map.get("INBOX.md").map(Vec::as_slice), Some(b"inbox".as_slice()));
    assert_eq!(map.get("QUESTIONS.md").map(Vec::as_slice), Some(b"questions".as_slice()));
    assert_eq!(map.get("STATUS.md").map(Vec::as_slice), Some(b"status".as_slice()));
}

#[test]
fn git_snapshots_loader_trait_propagates_missing_ref() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_commit(dir.path());
    let loader = GitSnapshotLoader::new(&repo);
    let err = loader.load_snapshot("missing", 1).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("snapshot load failed"), "got: {msg}");
}
