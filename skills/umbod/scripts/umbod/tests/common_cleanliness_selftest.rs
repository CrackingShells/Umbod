//! Self-test proving `assert_repo_clean_tracked`, `assert_repo_clean_untracked`,
//! and `assert_unrelated_staged_file_untouched` are not vacuous.
//!
//! This is the falsifiability proof the leaf spec requires: an
//! assertion that always passes is worse than none, and this suite
//! already shipped exactly that failure mode once (923 tests, zero
//! caught the `umbod ack` phantom-dirty-index bug). Each assertion
//! must:
//!
//!   1. PANIC on the specific corrupted/wrong shape it exists to catch.
//!   2. NOT panic on the genuine good case.
//!
//! For the two `assert_repo_clean_*` functions, the bad shape is a
//! repo whose on-disk index has gone phantom-stale (`HEAD == worktree`,
//! index differs). The corruption in [`corrupt_to_phantom_stale_index`]
//! never invokes any `umbod` command and never touches `repo.index()`:
//! it commits a new tree directly via a [`git2::TreeBuilder`], which is
//! exactly the "scratch-index commit that advances `HEAD` without
//! refreshing the on-disk index" shape that caused the real bug,
//! reproduced by hand.
//!
//! For `assert_unrelated_staged_file_untouched`, the bad shapes are:
//! the path landing in the tree it should be absent from, the staged
//! blob's content having changed, and the path having disappeared from
//! the index entirely. All three are distinct failure modes a
//! migrated commit site could introduce, so each gets its own panic
//! test — see the block below `payload_to_string`.

mod common;

use std::any::Any;
use std::fs;
use std::panic;
use std::path::Path;

use git2::Repository;
use tempfile::{tempdir, TempDir};

/// A repo with `tracked.txt` committed via the real on-disk index, so
/// index, `HEAD`, and worktree all agree. The tempdir is returned
/// alongside the repo to keep it alive for the caller's duration.
fn setup_clean_repo() -> (TempDir, Repository) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    fs::write(dir.path().join("tracked.txt"), "v1\n").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("tracked.txt")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let parent = repo.head().unwrap().peel_to_commit().unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "add tracked.txt", &tree, &[&parent])
            .unwrap();
    }
    (dir, repo)
}

/// Corrupt `repo` (rooted at `dir`) into the phantom-stale-index shape:
/// advance `HEAD` and the worktree file to a new blob for
/// `tracked.txt`, WITHOUT touching the on-disk index at all, so the
/// index keeps pointing at the pre-change blob.
///
/// Built from [`git2::Repository::treebuilder`] + [`Repository::commit`]
/// directly — never `repo.index()`, and never any `umbod` command —
/// so the resulting corruption is not a side effect of the library
/// under test.
fn corrupt_to_phantom_stale_index(dir: &Path, repo: &Repository) {
    // Advance the worktree file first, so worktree == the new HEAD
    // blob once the commit below lands.
    fs::write(dir.join("tracked.txt"), "v2\n").unwrap();

    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let head_tree = head_commit.tree().unwrap();
    let new_blob = repo.blob(b"v2\n").unwrap();
    let mut builder = repo.treebuilder(Some(&head_tree)).unwrap();
    builder.insert("tracked.txt", new_blob, 0o100_644).unwrap();
    let new_tree_oid = builder.write().unwrap();
    let new_tree = repo.find_tree(new_tree_oid).unwrap();

    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "scratch-index commit (never refreshes the on-disk index)",
        &new_tree,
        &[&head_commit],
    )
    .unwrap();

    // Sanity-check the corruption actually landed: the on-disk index
    // must still hold the STALE (v1) blob. If this ever stops being
    // true (e.g. because `Repository::commit` started touching the
    // live index), the premise this test relies on is gone, so fail
    // loudly here rather than have the tests below pass for the wrong
    // reason.
    let idx = repo.index().unwrap();
    let entry = idx
        .get_path(Path::new("tracked.txt"), 0)
        .expect("corruption setup: tracked.txt must still be indexed");
    let idx_blob = repo.find_blob(entry.id).unwrap();
    assert_eq!(
        idx_blob.content(),
        b"v1\n",
        "corruption setup failed: the on-disk index already reflects the new blob; \
         the phantom-stale-index premise this test relies on no longer holds"
    );
}

/// Best-effort extraction of a panic payload's message, for asserting
/// on panic *content* (not just occurrence).
///
/// Takes `&Box<dyn Any + Send>` (the exact error type
/// `panic::catch_unwind` returns) rather than `&(dyn Any + Send)`: the
/// latter relies on an implicit `&Box<T> -> &T` deref coercion at the
/// call site that, empirically, does not fire the same way here — a
/// downcast against it silently falls through to the `else` branch
/// instead of matching. Confirmed by isolated repro; matching the
/// concrete `Box` type sidesteps the coercion entirely.
fn payload_to_string(payload: &Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else {
        "<non-string panic payload>".to_owned()
    }
}

#[test]
fn assert_repo_clean_tracked_panics_on_phantom_stale_index() {
    let (dir, repo) = setup_clean_repo();
    corrupt_to_phantom_stale_index(dir.path(), &repo);

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_repo_clean_tracked(&repo, "selftest");
    }));
    let payload = match result {
        Ok(()) => panic!(
            "assert_repo_clean_tracked must PANIC on a phantom-stale index, but it did not"
        ),
        Err(payload) => payload,
    };
    let msg = payload_to_string(&payload);
    assert!(
        msg.contains("phantom-stale index"),
        "panic message must name the phantom-stale-index diagnosis; got: {msg}"
    );
}

#[test]
fn assert_repo_clean_tracked_does_not_panic_on_clean_repo() {
    let (_dir, repo) = setup_clean_repo();
    // No corruption — index, HEAD, and worktree all agree.
    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_repo_clean_tracked(&repo, "selftest");
    }));
    if let Err(payload) = result {
        panic!(
            "assert_repo_clean_tracked must NOT panic on a genuinely clean repo; it panicked \
             with: {}",
            payload_to_string(&payload)
        );
    }
}

#[test]
fn assert_repo_clean_untracked_panics_on_phantom_stale_index() {
    let (dir, repo) = setup_clean_repo();
    corrupt_to_phantom_stale_index(dir.path(), &repo);

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_repo_clean_untracked(&repo, "selftest");
    }));
    let payload = match result {
        Ok(()) => panic!(
            "assert_repo_clean_untracked must PANIC on a phantom-stale index, but it did not"
        ),
        Err(payload) => payload,
    };
    let msg = payload_to_string(&payload);
    assert!(
        msg.contains("phantom-stale index"),
        "panic message must name the phantom-stale-index diagnosis; got: {msg}"
    );
}

#[test]
fn assert_repo_clean_untracked_does_not_panic_on_clean_repo() {
    let (_dir, repo) = setup_clean_repo();
    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_repo_clean_untracked(&repo, "selftest");
    }));
    if let Err(payload) = result {
        panic!(
            "assert_repo_clean_untracked must NOT panic on a genuinely clean repo; it panicked \
             with: {}",
            payload_to_string(&payload)
        );
    }
}

// ---------------------------------------------------------------------------
// assert_unrelated_staged_file_untouched
// ---------------------------------------------------------------------------

/// A repo with only the seed commit from `common::init_repo_with_main_commit`
/// (`README.md`). Used as the "clean" baseline for
/// `assert_unrelated_staged_file_untouched` self-tests: its `HEAD` tree
/// never contains any of the paths those tests stage, so the
/// tree-absence half of the assertion is satisfied by construction and
/// each test can isolate the specific failure mode it targets.
fn setup_bare_repo() -> (TempDir, Repository) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    (dir, repo)
}

/// Stage `content` for `rel_path` in `repo`'s on-disk index (add +
/// write), without committing.
fn stage_file(dir: &Path, repo: &Repository, rel_path: &str, content: &[u8]) {
    fs::write(dir.join(rel_path), content).unwrap();
    let mut idx = repo.index().unwrap();
    idx.add_path(Path::new(rel_path)).unwrap();
    idx.write().unwrap();
}

#[test]
fn assert_unrelated_staged_file_untouched_panics_when_path_present_in_tree() {
    // `tracked.txt` IS in this repo's HEAD tree (committed by
    // `setup_clean_repo`), so asserting it is absent must panic.
    let (_dir, repo) = setup_clean_repo();
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_unrelated_staged_file_untouched(&repo, head_oid, "tracked.txt", b"v1\n");
    }));
    let payload = match result {
        Ok(()) => panic!(
            "assert_unrelated_staged_file_untouched must PANIC when the path is present in the \
             tree, but it did not"
        ),
        Err(payload) => payload,
    };
    let msg = payload_to_string(&payload);
    assert!(
        msg.contains("to be absent from tree") && msg.contains("but it is present"),
        "panic message must name the tree-presence violation; got: {msg}"
    );
}

#[test]
fn assert_unrelated_staged_file_untouched_panics_when_staged_blob_changed() {
    // `staged.txt` is absent from this bare repo's HEAD tree, so the
    // tree-absence half is satisfied; the staged blob's content is
    // then advanced from A to B, so asserting it still equals A must
    // panic — this is the half that catches "the command clobbered
    // the user's staged content", distinct from "the command
    // committed it" (covered by the previous test).
    let (dir, repo) = setup_bare_repo();
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();

    stage_file(dir.path(), &repo, "staged.txt", b"content A\n");
    stage_file(dir.path(), &repo, "staged.txt", b"content B\n");

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_unrelated_staged_file_untouched(
            &repo,
            head_oid,
            "staged.txt",
            b"content A\n",
        );
    }));
    let payload = match result {
        Ok(()) => panic!(
            "assert_unrelated_staged_file_untouched must PANIC when the staged blob has \
             changed, but it did not"
        ),
        Err(payload) => payload,
    };
    let msg = payload_to_string(&payload);
    assert!(
        msg.contains("must be unchanged"),
        "panic message must name the blob-content violation; got: {msg}"
    );
}

#[test]
fn assert_unrelated_staged_file_untouched_panics_when_missing_from_index() {
    // `staged.txt` is staged, then removed from the index entirely
    // (e.g. as if a buggy commit path had swept it up and cleared its
    // index entry instead of leaving it staged). Treating
    // absent-from-index as success would defeat the whole point of
    // this assertion, so it must panic rather than pass.
    let (dir, repo) = setup_bare_repo();
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();

    stage_file(dir.path(), &repo, "staged.txt", b"content A\n");
    {
        let mut idx = repo.index().unwrap();
        idx.remove_path(Path::new("staged.txt")).unwrap();
        idx.write().unwrap();
    }

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_unrelated_staged_file_untouched(
            &repo,
            head_oid,
            "staged.txt",
            b"content A\n",
        );
    }));
    let payload = match result {
        Ok(()) => panic!(
            "assert_unrelated_staged_file_untouched must PANIC when the path is missing from \
             the index entirely, but it did not"
        ),
        Err(payload) => payload,
    };
    let msg = payload_to_string(&payload);
    assert!(
        msg.contains("still be staged in the index") && msg.contains("but it is absent"),
        "panic message must name the index-absence violation; got: {msg}"
    );
}

#[test]
fn assert_unrelated_staged_file_untouched_does_not_panic_on_genuine_good_case() {
    // The good case this assertion exists to let pass: absent from the
    // tree, still staged, unchanged bytes.
    let (dir, repo) = setup_bare_repo();
    let head_oid = repo.head().unwrap().peel_to_commit().unwrap().id();

    stage_file(dir.path(), &repo, "staged.txt", b"content A\n");

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        common::assert_unrelated_staged_file_untouched(
            &repo,
            head_oid,
            "staged.txt",
            b"content A\n",
        );
    }));
    if let Err(payload) = result {
        panic!(
            "assert_unrelated_staged_file_untouched must NOT panic on the genuine good case; \
             it panicked with: {}",
            payload_to_string(&payload)
        );
    }
}
