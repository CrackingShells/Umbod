//! The repository-cleanliness assertion.
//!
//! This is the load-bearing part of the `tests/common/` module: the
//! bug this campaign fixes (`umbod ack` leaving the on-disk git index
//! holding pre-commit blobs, so `git status` reports a phantom `MM` on
//! files identical to `HEAD`) shipped and survived undetected because
//! the suite asserted *that a commit landed* and never *that the
//! repository was clean afterwards*. These two functions are that
//! missing assertion.
//!
//! Two named functions rather than one boolean-parameterised one, so a
//! call site reads its own intent without following a jump to the
//! signature:
//!   - [`assert_repo_clean_tracked`] — tracked content only
//!     (`include_untracked(false)`).
//!   - [`assert_repo_clean_untracked`] — tracked AND untracked content
//!     (`include_untracked(true)`).
//!
//! Both use `include_ignored(false)`.
//!
//! The split is forced by a real fixture hazard, not a style
//! preference: [`umbod::state::reset_stall_counter`] writes
//! `<topic_root>/.umbod/`, and only fixtures that run production
//! `run_init` plant the `.umbod/` gitignore rule that makes that
//! directory disappear from an untracked-inclusive status scan.
//! `cmd_ack.rs`, `cmd_inbox_ack.rs`, and `cmd_begin_cycle.rs` plant no
//! `.gitignore` at all, so those MUST use [`assert_repo_clean_tracked`]
//! — the untracked form would flag `.umbod/` as dirty for a reason that
//! has nothing to do with the invariant under test.
//! `tests/cmd_begin_cycle.rs:858-866`'s hand-rolled tracked-only check
//! is the existing canonical usage this factors out.
//!
//! The diagnostic below mirrors `tests/e2e/lib.sh`'s
//! `assert_three_hash` / `_print_three_hash_diagnostic` (bash) so a
//! Rust failure and a bash failure are recognisably the same report:
//! porcelain-style two-letter status flags, the index / HEAD /
//! worktree blob OIDs, their three pairwise equality results, and a
//! one-line DIAGNOSIS distinguishing a phantom-stale index (`HEAD ==
//! worktree`, index differs — the shipped bug's shape) from a genuine
//! unresolved edit (all three differ).

use std::fmt::Write as _;
use std::path::Path;

use git2::{Oid, Repository, Status, StatusOptions};

/// Assert `repo` has no dirty TRACKED content: no staged or unstaged
/// change to any path already known to git. Untracked files are not
/// considered (`include_untracked(false)`); ignored files never are
/// (`include_ignored(false)`).
///
/// `context` is folded into the panic message so a failure inside
/// shared fixture code still names which command's invariant broke.
///
/// # Panics
///
/// Panics with a per-path blob-triple diagnostic if any tracked path
/// is dirty.
pub fn assert_repo_clean_tracked(repo: &Repository, context: &str) {
    assert_repo_clean(repo, context, false);
}

/// Assert `repo` has no dirty tracked OR untracked content
/// (`include_untracked(true)`, `include_ignored(false)`). Only use this
/// stricter form for fixtures that ran production `run_init` (and so
/// inherit the `.umbod/` gitignore rule) — see the module doc for why
/// fixtures that plant no `.gitignore` must use
/// [`assert_repo_clean_tracked`] instead. `tests/cmd_begin_cycle.rs:858`
/// is the existing usage this mirrors in spirit.
///
/// # Panics
///
/// Panics with a per-path blob-triple diagnostic if any tracked or
/// untracked path is dirty.
pub fn assert_repo_clean_untracked(repo: &Repository, context: &str) {
    assert_repo_clean(repo, context, true);
}

fn assert_repo_clean(repo: &Repository, context: &str, include_untracked: bool) {
    let mut opts = StatusOptions::new();
    opts.include_untracked(include_untracked).include_ignored(false);
    let statuses = repo
        .statuses(Some(&mut opts))
        .expect("assert_repo_clean: could not read repository status");
    if statuses.is_empty() {
        return;
    }

    let scope = if include_untracked {
        "tracked+untracked"
    } else {
        "tracked"
    };
    let mut report = String::new();
    let _ = writeln!(
        report,
        "repo not clean ({scope}) after `{context}`: {} dirty {}",
        statuses.len(),
        if statuses.len() == 1 { "entry" } else { "entries" },
    );
    for entry in statuses.iter() {
        let path = entry.path().unwrap_or("<non-utf8 path>");
        let _ = write!(report, "{}", format_offending_path(repo, path, entry.status()));
    }
    panic!("{report}");
}

/// Porcelain-style two-letter status flags for `status`, in the same
/// `XY` shape `git status --short` prints (index column, then worktree
/// column; `??` for a wholly untracked path).
fn flags_to_short_str(status: Status) -> String {
    const INDEX_MASK: Status = Status::INDEX_NEW
        .union(Status::INDEX_MODIFIED)
        .union(Status::INDEX_DELETED)
        .union(Status::INDEX_RENAMED)
        .union(Status::INDEX_TYPECHANGE);

    if status.contains(Status::WT_NEW) && !status.intersects(INDEX_MASK) {
        return "??".to_owned();
    }
    let x = if status.contains(Status::INDEX_NEW) {
        'A'
    } else if status.contains(Status::INDEX_MODIFIED) {
        'M'
    } else if status.contains(Status::INDEX_DELETED) {
        'D'
    } else if status.contains(Status::INDEX_RENAMED) {
        'R'
    } else if status.contains(Status::INDEX_TYPECHANGE) {
        'T'
    } else {
        ' '
    };
    let y = if status.contains(Status::WT_NEW) {
        '?'
    } else if status.contains(Status::WT_MODIFIED) {
        'M'
    } else if status.contains(Status::WT_DELETED) {
        'D'
    } else if status.contains(Status::WT_RENAMED) {
        'R'
    } else if status.contains(Status::WT_TYPECHANGE) {
        'T'
    } else {
        ' '
    };
    format!("{x}{y}")
}

/// The index's blob `Oid` for `rel_path`, or `None` if it is not
/// currently staged.
fn index_blob_oid(repo: &Repository, rel_path: &str) -> Option<Oid> {
    let idx = repo.index().ok()?;
    idx.get_path(Path::new(rel_path), 0).map(|entry| entry.id)
}

/// `HEAD`'s blob `Oid` for `rel_path`, or `None` if `HEAD` is unborn or
/// the path is absent from `HEAD`'s tree.
fn head_blob_oid(repo: &Repository, rel_path: &str) -> Option<Oid> {
    let head = repo.head().ok()?;
    let commit = head.peel_to_commit().ok()?;
    let tree = commit.tree().ok()?;
    tree.get_path(Path::new(rel_path)).ok().map(|entry| entry.id())
}

/// The worktree file's blob `Oid` for `rel_path` computed directly from
/// its on-disk bytes (equivalent to `git hash-object`, and — critically
/// — without writing anything to the object database), or `None` if the
/// file is absent.
fn worktree_blob_oid(repo: &Repository, rel_path: &str) -> Option<Oid> {
    let workdir = repo.workdir()?;
    let abs_path = workdir.join(rel_path);
    if !abs_path.is_file() {
        return None;
    }
    Oid::hash_file(git2::ObjectType::Blob, &abs_path).ok()
}

fn opt_oid_str(oid: Option<Oid>) -> String {
    oid.map_or_else(|| "<absent>".to_owned(), |o| o.to_string())
}

fn opt_eq(a: Option<Oid>, b: Option<Oid>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a == b)
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "NO"
    }
}

/// One offending path's full diagnostic block: porcelain flags, the
/// index/HEAD/worktree blob-triple, their three pairwise equalities,
/// and a one-line DIAGNOSIS. Shape mirrors
/// `tests/e2e/lib.sh::_print_three_hash_diagnostic` so a Rust failure
/// and a bash failure read as the same report.
fn format_offending_path(repo: &Repository, rel_path: &str, status: Status) -> String {
    let flags = flags_to_short_str(status);
    let idx = index_blob_oid(repo, rel_path);
    let head = head_blob_oid(repo, rel_path);
    let wt = worktree_blob_oid(repo, rel_path);

    let idx_eq_head = opt_eq(idx, head);
    let head_eq_wt = opt_eq(head, wt);
    let idx_eq_wt = opt_eq(idx, wt);

    let diagnosis = if idx_eq_head && head_eq_wt {
        "fully consistent (status flags disagree with the blob triple — investigate the status call itself)."
    } else if head.is_some() && head_eq_wt && !idx_eq_head {
        "phantom-stale index — HEAD == worktree, but the on-disk index still holds a DIFFERENT (pre-commit) blob. \
         This is the shape of the shipped `umbod ack` defect."
    } else if idx.is_some() && idx_eq_head && !idx_eq_wt {
        "genuine unstaged edit — index and HEAD agree; only the worktree has changed since."
    } else {
        "index, HEAD, and worktree all diverge from one another."
    };

    let mut out = String::new();
    let _ = writeln!(out, "  [{flags}] {rel_path}");
    let _ = writeln!(out, "    --- three-hash triple: {rel_path} ---");
    let _ = writeln!(out, "    index    (index entry blob)     = {}", opt_oid_str(idx));
    let _ = writeln!(out, "    HEAD     (HEAD:{rel_path})       = {}", opt_oid_str(head));
    let _ = writeln!(out, "    worktree (blob hash of on-disk)  = {}", opt_oid_str(wt));
    let _ = writeln!(out, "    index == HEAD?      {}", yes_no(idx_eq_head));
    let _ = writeln!(out, "    HEAD == worktree?   {}", yes_no(head_eq_wt));
    let _ = writeln!(out, "    index == worktree?  {}", yes_no(idx_eq_wt));
    let _ = writeln!(out, "    DIAGNOSIS: {diagnosis}");
    out
}

/// Assert `rel_path` is absent from the tree reachable from
/// `tree_oid_or_commit` (resolved as a commit first, falling back to a
/// direct tree lookup) AND still present in the on-disk index with a
/// blob equal to `expected_bytes`.
///
/// Factors out the scope-discipline pair hand-rolled in
/// `tests/cmd_ack.rs::cmd_ack_ignores_unrelated_staged_changes` so later
/// call sites (`begin-cycle`'s analogous scope-discipline test, and any
/// future migrated commit site) reuse one implementation instead of
/// re-deriving it.
///
/// # Panics
///
/// Panics if `tree_oid_or_commit` resolves to neither a commit nor a
/// tree, if `rel_path` is present in the tree, if `rel_path` is absent
/// from the index, or if the staged blob's content does not equal
/// `expected_bytes`.
pub fn assert_unrelated_staged_file_untouched(
    repo: &Repository,
    tree_oid_or_commit: Oid,
    rel_path: &str,
    expected_bytes: &[u8],
) {
    let tree = repo
        .find_commit(tree_oid_or_commit)
        .and_then(|commit| commit.tree())
        .or_else(|_| repo.find_tree(tree_oid_or_commit))
        .unwrap_or_else(|e| {
            panic!(
                "assert_unrelated_staged_file_untouched: `{tree_oid_or_commit}` is neither a \
                 commit nor a tree: {e}"
            )
        });

    assert!(
        tree.get_path(Path::new(rel_path)).is_err(),
        "expected `{rel_path}` to be absent from tree `{tree_oid_or_commit}`, but it is present"
    );

    let idx = repo.index().expect("assert_unrelated_staged_file_untouched: read index");
    let entry = idx.get_path(Path::new(rel_path), 0).unwrap_or_else(|| {
        panic!("expected `{rel_path}` to still be staged in the index, but it is absent")
    });
    let blob = repo
        .find_blob(entry.id)
        .expect("assert_unrelated_staged_file_untouched: read staged blob");
    assert_eq!(
        blob.content(),
        expected_bytes,
        "staged blob for `{rel_path}` must be unchanged"
    );
}
