//! Git operations: branch creation, checkout, snapshot refs, cycle tags, pre-commit hook.
//!
//! This module is the protocol-specific git layer for `umbod`. `umbod
//! begin-cycle` checks out `topic/<slug>` itself (see
//! [`checkout_topic_branch`]) before the cycle-boundary sync runs, so
//! this module implements the protocol operations the design plan
//! (R01 §"Git discipline") still requires the CLI to perform:
//!
//! 1. **Hidden snapshot refs** — `refs/umbod/snapshots/<slug>/<NNN>` capture
//!    the four PI files (INTENT/INBOX/QUESTIONS/STATUS) at every
//!    `begin-cycle`. They live under `refs/umbod/`, not `refs/heads/`, so
//!    they never appear in `git log`. `umbod diff` is a `git diff` between
//!    two such refs.
//! 2. **Cycle tags** — lightweight tag `cycle/<slug>/<NNN>` at the cycle's
//!    final commit. Replay-from-git is a load-bearing invariant:
//!    `git checkout cycle/<slug>/<NNN>` reproduces the cycle exactly.
//! 3. **Pre-commit hook** — installed by `umbod init` to run `umbod validate`
//!    on every commit. Idempotent via a `# umbod-managed` sentinel line so
//!    re-running `umbod init` on an existing project does not duplicate the
//!    hook nor stomp a hook the user wrote by hand.
//!
//! 4. **Scoped working-tree commits** — [`commit_scoped`] is the single
//!    canonical implementation of a pattern that used to be copied
//!    byte-for-byte across three call sites (`commands/pi/init.rs`,
//!    `commands/llm/inbox_ack.rs`, `commands/pi/ack.rs`): build a commit
//!    tree from a scratch [`git2::Index`] seeded from `HEAD`'s tree,
//!    overlay only the caller-named working-tree paths, commit to
//!    `HEAD`, then refresh the on-disk index for exactly those paths so
//!    `git status` does not go phantom-dirty. `commands/pi/ack.rs`'s
//!    prior copy omitted that last step, which is a confirmed production
//!    bug this function exists to retire. It does NOT absorb the
//!    parentless snapshot commits of item 1 or the two-parent merge
//!    commit in [`merge_no_ff`] — those have different parent and ref
//!    semantics and stay implemented directly.
//!
//! Branch creation (the `topic/<slug>` branch off `main`) uses `git2`
//! directly via [`create_topic_branch`].

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use git2::{ErrorCode, ObjectType, Oid, Repository};

use crate::commits::{format_message, CommitType};
use crate::identity::AuthorOverride;
use crate::state::{SnapshotLoader, PI_FILES};
use crate::ux::error::UmbodError;

// ===========================================================================
// Step 1: Branch ops
// ===========================================================================

/// Errors raised by the git_ops module.
///
/// Distinct from `state::StatusError` because this module's failure modes
/// are git-shaped (libgit2, subprocess exit codes) rather than
/// frontmatter-shaped.
// EXHAUSTIVE: every external failure mode (libgit2, subprocess, I/O,
// validation) is enumerated. New variants are protocol-visible additions
// (e.g. signing-related failures would mean we adopted GPG signing).
#[derive(Debug, thiserror::Error)]
pub enum GitOpsError {
    /// libgit2 returned an error.
    #[error("git error: {0}")]
    Git(#[from] git2::Error),
    /// I/O failure (file create, hook write, etc.).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// `git` subprocess exited non-zero. Captures the joined argv and
    /// stderr so the caller can surface a precise diagnostic.
    #[error("git subprocess `{argv}` failed (status {status}): {stderr}")]
    Subprocess {
        /// Joined argv of the `git` invocation that failed.
        argv: String,
        /// Process exit status as a string (`signal: …` on Unix when killed).
        status: String,
        /// Captured stderr, trimmed of trailing whitespace.
        stderr: String,
    },
    /// Caller-side invariant violated (slug collision, dirty tree, missing
    /// branch where one was required, etc.). The string carries a
    /// human-readable diagnostic — these errors are intended for direct
    /// surfacing to the PI.
    #[error("invalid git_ops invocation: {0}")]
    Invalid(String),
    /// A named ref (currently: a snapshot ref) does not exist.
    ///
    /// Distinguished from the catch-all [`Self::Git`] so callers can map
    /// it to a typed not-found signal instead of falling through to
    /// `E_INTERNAL`. Promoted only when the underlying [`git2::Error`]
    /// reports [`git2::ErrorCode::NotFound`] — see [`read_pi_snapshot`]'s
    /// promotion site — so every other libgit2 failure resolving a ref
    /// (corrupt repo, I/O error, …) still surfaces as [`Self::Git`].
    #[error("ref `{ref_name}` not found")]
    RefNotFound {
        /// The `refs/...` name that did not resolve.
        ref_name: String,
    },
}

/// Result alias for git_ops APIs.
pub type GitOpsResult<T> = std::result::Result<T, GitOpsError>;

/// Paths with uncommitted TRACKED changes (staged or unstaged) in `repo`.
///
/// Untracked and ignored files are excluded: an on-disk untracked
/// `cycles/cycle-NNN/` directory, or a freshly scaffolded file, is not
/// "dirty" for the purposes of the branch-moving gates. Paths are the
/// repo-relative strings libgit2 reports, in status order.
///
/// # Errors
///
/// [`git2::Error`] when libgit2 cannot read the repository status (the
/// raw type, so both [`GitOpsResult`] and `anyhow` callers can use `?`).
pub(crate) fn tracked_dirty_paths(repo: &Repository) -> std::result::Result<Vec<String>, git2::Error> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    Ok(statuses
        .iter()
        // BORROW: `path` borrows from the status entry; copy into an
        // owned String so the list outlives `statuses`.
        .filter_map(|entry| entry.path().map(str::to_owned))
        .collect())
}

/// True when `repo` has uncommitted TRACKED changes (staged or unstaged).
///
/// The single dirty-tree predicate shared by [`create_topic_branch`],
/// [`checkout_branch`] and [`merge_no_ff`]: `include_untracked(false)`,
/// `include_ignored(false)`.
///
/// # Errors
///
/// [`git2::Error`] when libgit2 cannot read the repository status.
pub(crate) fn tracked_tree_is_dirty(repo: &Repository) -> std::result::Result<bool, git2::Error> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    Ok(!repo.statuses(Some(&mut opts))?.is_empty())
}

/// Create the `topic/<slug>` branch off the current `HEAD` of `repo`.
///
/// Refuses if:
/// - the branch already exists (would silently re-point on overwrite),
/// - the working tree has unstaged or staged changes (would carry PI work
///   into the topic branch unintentionally — fail loud).
///
/// Does NOT check out the branch. `umbod begin-cycle` performs the checkout
/// via [`checkout_topic_branch`] before the cycle-boundary sync runs.
///
/// # Errors
///
/// - [`GitOpsError::Invalid`] when the branch already exists or the
///   working tree is dirty.
/// - [`GitOpsError::Git`] for any libgit2 failure (no `HEAD`, detached
///   `HEAD`, branch creation failure).
pub fn create_topic_branch(repo: &Repository, slug: &str) -> GitOpsResult<()> {
    let branch_name = format!("topic/{slug}");

    // Refuse if the branch already exists.
    if repo.find_branch(&branch_name, git2::BranchType::Local).is_ok() {
        return Err(GitOpsError::Invalid(format!(
            "branch `{branch_name}` already exists; refusing to overwrite"
        )));
    }

    // Refuse on dirty tree. `git2::Status::is_empty()` covers both staged
    // and unstaged changes; we exclude untracked since `umbod init` may
    // legitimately scaffold new files before this call. The leaf spec
    // says "refuses if … working tree is dirty"; we read that as
    // "tracked changes pending", consistent with `committing-changes`.
    let dirty = tracked_dirty_paths(repo)?;
    if !dirty.is_empty() {
        return Err(GitOpsError::Invalid(format!(
            "working tree has uncommitted tracked changes in: {}",
            describe_paths(&dirty)
        )));
    }

    // Resolve HEAD to a commit and create the branch from it.
    let head = repo.head()?.peel_to_commit()?;
    repo.branch(&branch_name, &head, false)?;
    Ok(())
}

/// Expected refusal shape from [`checkout_branch`]'s inner `Result`.
///
/// Every variant is a condition the primitive detects itself before
/// touching the working tree or `HEAD`; the caller owns the user-facing
/// wording (e.g. `checkout_topic_branch` words each variant for
/// `begin-cycle`, `finish-cycle`'s realign words them as a warning), so
/// the enum carries no message of its own — only the facts.
// EXHAUSTIVE: these are the only three conditions the primitive itself
// gates on before checkout. A new variant means a new pre-checkout
// invariant the primitive is asked to enforce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutBlock {
    /// The working tree has uncommitted tracked changes (untracked and
    /// ignored files excluded — see the dirty-tree gate below).
    DirtyTree,
    /// `branch_name` does not exist as a local branch.
    BranchMissing,
    /// `branch_name` is the checked-out branch of another worktree of the
    /// same repository, at `path` (see [`branch_checked_out_elsewhere`]).
    CheckedOutElsewhere {
        /// Working directory of the worktree that holds the branch.
        path: PathBuf,
    },
}

/// Switch HEAD to `branch_name`, or return `Ok(Ok(()))` if already there.
///
/// This is the generic safe-checkout primitive shared by
/// [`checkout_topic_branch`] and any future caller that needs the same
/// semantics under a different branch name: no-op short-circuit when
/// HEAD already resolves to `branch_name`; otherwise gate on a clean
/// tracked tree, confirm the branch exists, then perform a non-force
/// checkout and move `HEAD`.
///
/// The dirty-tree gate uses the same options as [`create_topic_branch`]:
/// untracked and ignored files are excluded, so an on-disk untracked
/// `cycles/cycle-NNN/` directory does not block the switch.
///
/// A safe (non-force) checkout is used intentionally: untracked files are
/// preserved, and any residual conflict that the dirty-tree gate could not
/// see (an untracked file where the target branch tracks one, an unclean
/// index from a prior interrupted merge) surfaces as a
/// [`UmbodError::Refused`] naming the colliding paths rather than being
/// silently clobbered.
///
/// The nested `Result` mirrors [`MergeNoFfResult`]: an expected block
/// ([`CheckoutBlock::DirtyTree`] or [`CheckoutBlock::BranchMissing`]) is
/// data the caller words for itself, while a genuine libgit2 failure
/// stays in the outer `Err`.
///
/// # Errors
///
/// - Outer [`UmbodError::Refused`] when the safe checkout meets a
///   conflicting local file (nothing was written; HEAD is unmoved).
/// - Outer [`anyhow::Error`] for any other libgit2 failure (HEAD
///   unresolvable, status read failure, peel or checkout failure,
///   `set_head` failure).
/// - Inner [`Err(CheckoutBlock::DirtyTree)`] when the working tree has
///   uncommitted tracked changes.
/// - Inner [`Err(CheckoutBlock::BranchMissing)`] when `branch_name` does
///   not exist as a local branch.
/// - Inner [`Err(CheckoutBlock::CheckedOutElsewhere)`] when another
///   worktree of the repository has `branch_name` checked out.
pub fn checkout_branch(repo: &Repository, branch_name: &str) -> Result<Result<(), CheckoutBlock>> {
    // No-op if HEAD is already on the target branch.
    let head = repo
        .head()
        .with_context(|| format!("could not read HEAD; expected branch `{branch_name}`"))?;
    // BORROW: `shorthand` returns a borrowed view of the ref name
    // owned by `head`; we copy into a String so the check outlives `head`.
    let current: String = head
        .shorthand()
        .map_or_else(|| "<detached>".to_owned(), str::to_owned);
    if current == branch_name {
        return Ok(Ok(()));
    }

    // A branch another worktree holds must not be checked out here too:
    // `set_head` would fail only after `checkout_tree` already rewrote
    // this worktree.
    if let Some(path) = branch_checked_out_elsewhere(repo, branch_name)? {
        return Ok(Err(CheckoutBlock::CheckedOutElsewhere { path }));
    }

    // Gate on dirty tracked tree — same predicate as `create_topic_branch`.
    if tracked_tree_is_dirty(repo)
        .with_context(|| "checkout_branch: could not read repository status")?
    {
        return Ok(Err(CheckoutBlock::DirtyTree));
    }

    // Resolve the branch. Absent branch → caller-worded refusal.
    let Ok(branch) = repo.find_branch(branch_name, git2::BranchType::Local) else {
        return Ok(Err(CheckoutBlock::BranchMissing));
    };

    // Peel the branch ref to its tree object for checkout_tree.
    let branch_ref = branch.into_reference();
    let target_obj = branch_ref
        .peel(git2::ObjectType::Commit)
        .with_context(|| format!("could not peel `{branch_name}` to a commit"))?;

    // Safe checkout (not force): preserves untracked files; a conflicting
    // untracked or modified file is a refusal naming the colliding paths.
    checkout_new_tree_safely(repo, &target_obj, branch_name)?;

    let ref_name = format!("refs/heads/{branch_name}");
    repo.set_head(&ref_name)
        .with_context(|| format!("set_head to `{ref_name}` failed"))?;

    Ok(Ok(()))
}

/// Switch HEAD to `topic/<slug>`, or return `Ok(())` if already there.
///
/// This is the branch-alignment step `umbod begin-cycle` performs before
/// the cycle-boundary sync: if HEAD is already on `topic/<slug>` it is a
/// no-op; otherwise the function gates on a clean tracked tree and then
/// does a safe checkout of the branch.
///
/// Thin wrapper over [`checkout_branch`]: builds the `topic/<slug>`
/// branch name, delegates the safe-checkout mechanics, and maps
/// [`CheckoutBlock`] onto the refusal strings below. Each refusal states
/// the fact (which paths are dirty, which branch is absent, where the
/// branch is checked out) and prescribes nothing.
///
/// # Errors
///
/// **Intentionally returns `anyhow::Result` with [`UmbodError::Refused`]
/// rather than the module's [`GitOpsResult`].** `main.rs` downcasts the
/// anyhow chain for `UmbodError` (exit code `E_REFUSED`/7); a
/// `GitOpsError` would map to `E_INTERNAL`/15 instead. This mirrors the
/// deliberate carve-out [`assert_head_on_working_branch`] already made.
///
/// - [`UmbodError::Refused`] when the working tree has uncommitted tracked
///   changes (the refusal lists the dirty paths).
/// - [`UmbodError::Refused`] when the `topic/<slug>` branch does not exist.
/// - [`UmbodError::Refused`] when `topic/<slug>` is checked out in
///   another worktree (the refusal names that worktree's path).
/// - [`anyhow::Error`] for any libgit2 failure (HEAD unresolvable,
///   checkout failure).
pub fn checkout_topic_branch(repo: &Repository, slug: &str) -> Result<()> {
    let branch_name = format!("topic/{slug}");

    // EXHAUSTIVE: one refusal text per `CheckoutBlock` variant.
    match checkout_branch(repo, &branch_name)? {
        Ok(()) => Ok(()),
        Err(CheckoutBlock::DirtyTree) => {
            let dirty = tracked_dirty_paths(repo)
                .with_context(|| "could not read repository status for the refusal text")?;
            Err(UmbodError::Refused(format!(
                "working tree has uncommitted tracked changes in: {}",
                describe_paths(&dirty)
            ))
            .into())
        }
        Err(CheckoutBlock::BranchMissing) => {
            Err(UmbodError::Refused(format!("branch `{branch_name}` does not exist")).into())
        }
        Err(CheckoutBlock::CheckedOutElsewhere { path }) => Err(UmbodError::Refused(format!(
            "branch `{branch_name}` is checked out in another worktree at `{}`",
            path.display()
        ))
        .into()),
    }
}

/// Refuse if HEAD of `repo` is not on the configured working branch.
///
/// The eight STRICT callers — `pause`, `resume`, `reopen`, `close`,
/// `inbox`, `priority`, `answer`, `init` — reach this through
/// [`open_repo_on_working_branch`], which packages the
/// `Repository::open` + guard preamble each of them used to re-derive.
/// `ack` is the deliberate TENTH, tolerant caller: it opens
/// opportunistically (synthetic-topic tests use a non-git tempdir, so a
/// failed open means "no repo, no gate to enforce") and reaches this
/// via [`try_assert_working_branch`]. Note the guard itself still
/// refuses in the tolerant case once a repo IS present — only the open
/// failure is swallowed.
///
/// These subcommands edit the four
/// protocol-canonical PI files under `__threads__/<slug>/`, which
/// live on the working branch post-amendment-A1. Running any of them
/// while HEAD points elsewhere (typically a `topic/<slug>` checkout
/// left by `umbod begin-cycle`) would land the mutation on the wrong
/// branch silently.
///
/// The check reads HEAD's shorthand and compares it against the
/// configured working branch (resolved via [`working_branch`],
/// defaulting to `main`). Detached HEAD surfaces as `<detached>` in
/// the diagnostic. Mirrors
/// [`checkout_topic_branch`] in
/// shape; refusal carries [`UmbodError::Refused`] (`E_REFUSED`, exit
/// code 7) so the CLI surface maps it onto the documented exit code
/// without each handler re-stamping the error envelope.
///
/// # Errors
///
/// - [`anyhow::Error`] when HEAD cannot be resolved at all (the repo
///   has no commits yet — pre-`umbod init` state);
/// - [`UmbodError::Refused`] (wrapped in `anyhow::Error`) when HEAD
///   is detached or on any branch other than the configured working
///   branch (default `main`, overridable via `umbod.pi.branch`). The
///   diagnostic names both the expected branch and the actual HEAD.
pub fn assert_head_on_working_branch(repo: &Repository) -> Result<()> {
    let expected = working_branch(repo);
    let head = repo
        .head()
        .with_context(|| format!("could not read HEAD; expected branch `{expected}`"))?;
    // BORROW: `shorthand` returns a borrowed view of the ref name
    // owned by `head`; we copy into a String for the diagnostic.
    let actual: String = head
        .shorthand()
        .map_or_else(|| "<detached>".to_owned(), str::to_owned);
    if actual == expected {
        return Ok(());
    }
    Err(UmbodError::Refused(format!(
        "umbod subcommand must run on `{expected}`; HEAD is on `{actual}`"
    ))
    .into())
}

/// Open the repo at `root` and assert its `HEAD` is on the configured
/// working branch, in one call.
///
/// Packages the two-line preamble eight PI-mutating handlers (`pause`,
/// `resume`, `reopen`, `close`, `inbox`, `priority`, `answer`,
/// `init`) each re-derive: `Repository::open(root)` with the context
/// string `"failed to open git repo at \`{}\`"`, immediately followed by
/// [`assert_head_on_working_branch`].
///
/// **`commands/pi/ack.rs` deliberately does NOT use this helper.** Its
/// open is opportunistic (`if let Ok(repo) = Repository::open(project_root)`)
/// because synthetic-topic tests exercise it against a non-git tempdir,
/// where a failed open means "no repo, no gate to enforce" rather than a
/// hard error — see [`try_assert_working_branch`] for that shape.
/// Routing `ack` through this strict helper would turn that tolerated
/// no-repo case into a hard failure and break `cmd_ack`'s tests.
///
/// # Errors
///
/// - [`anyhow::Error`] when `root` is not a git repository, or when
///   `HEAD` cannot be resolved at all (unborn `HEAD`).
/// - [`UmbodError::Refused`] (wrapped in `anyhow::Error`) when `HEAD` is
///   on any branch other than the configured working branch — see
///   [`assert_head_on_working_branch`].
pub(crate) fn open_repo_on_working_branch(root: &Path) -> Result<Repository> {
    let repo = Repository::open(root)
        .with_context(|| format!("failed to open git repo at `{}`", root.display()))?;
    assert_head_on_working_branch(&repo)?;
    Ok(repo)
}

/// Tolerant sibling of [`open_repo_on_working_branch`]: open `root` and
/// assert the branch guard only if a repo is actually there.
///
/// This is the exact shape `commands/pi/ack.rs` uses today
/// (`if let Ok(repo) = Repository::open(project_root) { assert_head_on_working_branch(&repo)?; }`):
/// when `root` is not a git repository (or otherwise fails to open),
/// that is treated as "no repo, no gate to enforce" and this function
/// returns `Ok(())` rather than propagating the open failure. This
/// tolerance exists for synthetic-topic tests that run `ack` against a
/// non-git tempdir. When `root` *does* open as a repo, the branch guard
/// is enforced exactly as [`assert_head_on_working_branch`] specifies,
/// and a refusal propagates normally.
///
/// Do not use this for the nine strict call sites — use
/// [`open_repo_on_working_branch`] there instead, so a missing repo at
/// those sites is a hard error rather than a silently skipped gate.
///
/// # Errors
///
/// - [`UmbodError::Refused`] (wrapped in `anyhow::Error`) when `root`
///   opens as a repo but `HEAD` is not on the configured working
///   branch.
/// - [`anyhow::Error`] when `root` opens as a repo but `HEAD` cannot be
///   resolved at all (unborn `HEAD`).
/// - Never errors solely because `root` is not a git repository — that
///   case is the documented no-op.
pub(crate) fn try_assert_working_branch(root: &Path) -> Result<()> {
    if let Ok(repo) = Repository::open(root) {
        assert_head_on_working_branch(&repo)?;
    }
    Ok(())
}

/// Read `umbod.pi.branch` from git config. Returns `None` when the key is
/// absent, the config cannot be opened, the value is not valid UTF-8,
/// or the trimmed value is empty.
fn working_branch_config(repo: &Repository) -> Option<String> {
    let cfg = repo.config().ok()?;
    let raw = cfg.get_string("umbod.pi.branch").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // BORROW: `trimmed` is a borrowed slice of `raw`; we allocate an
    // owned String to return an independent value whose lifetime is not
    // tied to `raw`.
    Some(trimmed.to_owned())
}

/// Resolve the PI working branch from git config, defaulting to `main`.
///
/// Reads the git config key `umbod.pi.branch` (trimmed). A missing key,
/// empty or whitespace-only value, or any config-read error all resolve
/// to `"main"`. The default covers the most common single-branch workflow
/// so callers never need to handle an absent config entry explicitly.
#[must_use]
pub fn working_branch(repo: &Repository) -> String {
    working_branch_config(repo).unwrap_or_else(|| "main".to_owned())
}

/// The `<slug>` half of HEAD's branch name, iff HEAD is on `topic/<slug>`.
///
/// Returns `None` — not an error — for every shape that is not "on a
/// `topic/*` branch":
/// - HEAD is detached (its shorthand is the literal `"HEAD"`, which does
///   not carry the `topic/` prefix);
/// - the repo has no commits yet, so `repo.head()` itself returns `Err`
///   (pre-`umbod init` state);
/// - HEAD is on some other branch, including one that merely *contains*
///   the substring `"topic"` without the exact `topic/` prefix (e.g.
///   `"my-topic-experiment"`).
///
/// This is the single implementation absorbed from the inline
/// `shorthand().starts_with("topic/")` copy that used to live in
/// [`crate::validate::check_intent_write_protection`].
#[must_use]
pub fn topic_slug_from_head(repo: &Repository) -> Option<String> {
    let head = repo.head().ok()?;
    // BORROW: `shorthand` returns a borrowed view of the ref name owned
    // by `head`; `strip_prefix` + `to_owned` produce an independent
    // `String` before `head` drops.
    let shorthand = head.shorthand()?;
    shorthand.strip_prefix("topic/").map(str::to_owned)
}

// ===========================================================================
// Step 2: Snapshot refs for `umbod diff`
// ===========================================================================

/// Reference name for the snapshot of `slug`'s PI files at cycle `cycle`.
///
/// Format: `refs/umbod/snapshots/<slug>/<NNN>` with three-digit zero-pad.
/// Lives under `refs/umbod/` (not `refs/heads/`) so `git log`, `git
/// branch`, and `git tag` ignore it — the snapshot history is invisible
/// to the PI's normal git workflow.
#[must_use]
pub fn snapshot_ref_name(slug: &str, cycle: u32) -> String {
    format!("refs/umbod/snapshots/{slug}/{cycle:03}")
}

/// Output of [`diff_pi_snapshot`] — one entry per PI file that differs.
///
/// Entries with `from_bytes == to_bytes` are filtered out by the
/// implementation; an empty `entries` vector means "no differences".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffOutput {
    /// One entry per PI file that changed (or was added/removed) between
    /// the two compared snapshots.
    pub entries: Vec<DiffEntry>,
}

/// One file's diff within a [`DiffOutput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffEntry {
    /// Basename of the PI file (`INTENT.md`, `INBOX.md`, etc.).
    pub path: PathBuf,
    /// Bytes in the `from` snapshot (empty `Vec` if absent).
    pub from_bytes: Vec<u8>,
    /// Bytes in the `to` side (empty `Vec` if absent).
    pub to_bytes: Vec<u8>,
}

/// Write a snapshot of the four PI files for `(slug, cycle)` and update
/// the hidden ref to point at it.
///
/// Builds a tree containing each `(path, bytes)` pair as a blob, creates
/// a tree-only commit (no parent — the commit's only purpose is to anchor
/// the tree under a ref), and force-updates `refs/umbod/snapshots/<slug>/<NNN>`
/// to that commit.
///
/// Uses parent-less commits rather than raw tree refs because git tooling
/// (notably `git diff <ref> <ref>`) operates on commit-ish refs more
/// reliably; the cost is one extra small commit object per snapshot.
///
/// `sig` is used as both author and committer on the snapshot commit.
/// Callers resolve this once — typically via
/// [`crate::identity::agent_signature`] — and pass a shared borrow.
///
/// # Errors
///
/// - [`GitOpsError::Git`] for any libgit2 failure (blob/tree/commit
///   creation, ref update).
/// - [`GitOpsError::Invalid`] when a path argument is not a UTF-8 basename.
pub fn write_pi_snapshot(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    files: &[(&Path, Vec<u8>)],
    sig: &git2::Signature<'_>,
) -> GitOpsResult<Oid> {
    let mut treebuilder = repo.treebuilder(None)?;
    for (path, bytes) in files {
        let blob = repo.blob(bytes)?;
        // BORROW: file_name returns Option<&OsStr> — we restrict snapshots
        // to single-component basenames so the snapshot tree mirrors the
        // PI-file slot vocabulary directly.
        let name = path
            .file_name()
            .and_then(|os| os.to_str())
            .ok_or_else(|| {
                GitOpsError::Invalid(format!(
                    "snapshot path `{}` must be a UTF-8 basename",
                    path.display()
                ))
            })?;
        // 0o100644 is git's regular-file mode constant.
        // CAST: 0o100_644 as i32 is git's `FileMode::Blob`. Fixed protocol
        // constant (well within i32 range), not arithmetic — no truncation.
        treebuilder.insert(name, blob, 0o100_644)?;
    }
    let tree_oid = treebuilder.write()?;
    let tree = repo.find_tree(tree_oid)?;

    let message = format!("umbod snapshot: topic={slug} cycle={cycle:03}");
    let commit_oid = repo.commit(None, sig, sig, &message, &tree, &[])?;

    let ref_name = snapshot_ref_name(slug, cycle);
    repo.reference(&ref_name, commit_oid, true, "umbod: write_pi_snapshot")?;
    Ok(commit_oid)
}

/// Write a snapshot commit using a synthetic umbod identity.
///
/// Back-compat shim for tests: delegates to [`write_pi_snapshot`] with
/// a `Signature::now("umbod", "umbod@invalid.local")` so the many existing
/// test call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`write_pi_snapshot`] plus a libgit2 failure
/// if the fallback signature cannot be built.
#[allow(dead_code)]
pub fn write_pi_snapshot_compat(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    files: &[(&Path, Vec<u8>)],
) -> GitOpsResult<Oid> {
    let sig = git2::Signature::now("umbod", "umbod@invalid.local")?;
    write_pi_snapshot(repo, slug, cycle, files, &sig)
}

/// Read the snapshot for `(slug, cycle)` and return the file contents.
///
/// Each returned tuple is `(basename_pathbuf, bytes)`. Files appear in
/// the iteration order libgit2's tree returns them, which is sorted by
/// name — but callers should not rely on this and should match by
/// basename if order matters.
///
/// # Errors
///
/// - [`GitOpsError::RefNotFound`] when the snapshot ref itself does not
///   exist (libgit2 reports [`ErrorCode::NotFound`] on the lookup).
/// - [`GitOpsError::Git`] for any other libgit2 failure resolving the
///   ref or reading its tree/blobs.
/// - [`GitOpsError::Invalid`] when the snapshot tree contains a non-UTF-8
///   entry name (the writer never produces these; surfaces foreign-tool
///   tampering).
///
/// # Memory
///
/// Reads each blob fully into memory. The four PI files are bounded by
/// editor-friendly sizes (rarely > 100 KiB combined); streaming would
/// add complexity for no benefit at this scale.
pub fn read_pi_snapshot(
    repo: &Repository,
    slug: &str,
    cycle: u32,
) -> GitOpsResult<Vec<(PathBuf, Vec<u8>)>> {
    let ref_name = snapshot_ref_name(slug, cycle);
    // EXPLICIT: promote a missing-ref lookup to `RefNotFound` so callers
    // can distinguish "this ref does not exist" from any other libgit2
    // failure. `ErrorCode::NotFound` is `git_reference_lookup`'s own
    // documented not-found signal (GIT_ENOTFOUND) — every other code
    // (corrupt ODB, I/O, …) still falls through to `GitOpsError::Git`.
    let r = repo.find_reference(&ref_name).map_err(|e| {
        if e.code() == ErrorCode::NotFound {
            GitOpsError::RefNotFound {
                ref_name: ref_name.clone(),
            }
        } else {
            GitOpsError::Git(e)
        }
    })?;
    let commit = r.peel_to_commit()?;
    let tree = commit.tree()?;
    let mut out = Vec::with_capacity(PI_FILES.len());
    // Walk tree entries in their stored order. Tree entries are file-only
    // (we never insert subtrees), so we expect blob OIDs throughout.
    for entry in tree.iter() {
        let name = entry.name().ok_or_else(|| {
            GitOpsError::Invalid(format!(
                "snapshot ref `{ref_name}` contains a non-UTF-8 entry name"
            ))
        })?;
        if entry.kind() != Some(ObjectType::Blob) {
            // EXPLICIT: skip non-blob entries. The writer only inserts
            // blobs, so reaching this branch indicates a foreign tool
            // tampered with the ref; we surface that as "no data" rather
            // than panicking, and the validate path will flag the drift.
            continue;
        }
        let object = entry.to_object(repo)?;
        let blob = object.as_blob().ok_or_else(|| {
            GitOpsError::Invalid(format!(
                "snapshot tree entry `{name}` failed to peel to a blob"
            ))
        })?;
        out.push((PathBuf::from(name), blob.content().to_vec()));
    }
    Ok(out)
}

/// Compute a textual diff between two snapshots (or current vs snapshot).
///
/// `to_cycle == None` means "compare `from_cycle` snapshot against the
/// current contents of the PI files in the repo's working directory".
/// This is the default `umbod diff` mode (no `--to`).
///
/// # Errors
///
/// - [`GitOpsError::RefNotFound`] when either snapshot ref (`from_cycle`
///   or, in two-cycle mode, `to_cycle`) does not exist — see
///   [`read_pi_snapshot`].
/// - [`GitOpsError::Git`] for any other libgit2 failure resolving the
///   snapshot refs.
/// - [`GitOpsError::Io`] when reading current PI files (only in
///   `to_cycle == None` mode).
/// - [`GitOpsError::Invalid`] when the repo is bare (no working
///   directory to diff against in current-vs-snapshot mode).
pub fn diff_pi_snapshot(
    repo: &Repository,
    slug: &str,
    from_cycle: u32,
    to_cycle: Option<u32>,
) -> GitOpsResult<DiffOutput> {
    let from_files = read_pi_snapshot(repo, slug, from_cycle)?;
    let to_files = match to_cycle {
        Some(c) => read_pi_snapshot(repo, slug, c)?,
        None => read_current_pi_files(repo, slug)?,
    };

    let mut entries: Vec<DiffEntry> = Vec::new();
    for name in PI_FILES {
        let from_bytes = lookup_bytes(&from_files, name);
        let to_bytes = lookup_bytes(&to_files, name);
        if from_bytes != to_bytes {
            entries.push(DiffEntry {
                path: PathBuf::from(name),
                from_bytes,
                to_bytes,
            });
        }
    }
    Ok(DiffOutput { entries })
}

/// Read the four PI files from the topic-root in the repo's working
/// directory: `<workdir>/__threads__/<slug>/<NAME>`.
///
/// Missing files are returned as empty `Vec<u8>` so the diff layer can
/// distinguish them from genuinely-empty files only via prior knowledge
/// (mirrors `state::pi_files_hash`'s contract).
fn read_current_pi_files(repo: &Repository, slug: &str) -> GitOpsResult<Vec<(PathBuf, Vec<u8>)>> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitOpsError::Invalid("repository is bare".to_owned()))?;
    let topic_root = workdir.join("__threads__").join(slug);
    let mut out = Vec::with_capacity(PI_FILES.len());
    for name in PI_FILES {
        let p = topic_root.join(name);
        let bytes = match fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        out.push((PathBuf::from(name), bytes));
    }
    Ok(out)
}

/// Look up `name` in `files` (basename match); return its bytes or an
/// empty `Vec` if absent.
fn lookup_bytes(files: &[(PathBuf, Vec<u8>)], name: &str) -> Vec<u8> {
    files
        .iter()
        .find(|(p, _)| p.file_name().and_then(|os| os.to_str()) == Some(name))
        .map(|(_, b)| b.clone())
        .unwrap_or_default()
}

/// Concrete [`SnapshotLoader`] backed by the snapshot ref store.
///
/// Wraps a `&Repository` so callers can construct it cheaply and feed
/// it to [`crate::state::classify_signal`].
// TRAIT_OBJECT: consumers pass this as `&dyn SnapshotLoader` — see the
// trait declaration in `state.rs` for rationale.
pub struct GitSnapshotLoader<'a> {
    /// Borrowed repository handle. Lifetime tied to the caller's repo.
    repo: &'a Repository,
}

impl<'a> GitSnapshotLoader<'a> {
    /// Wrap a borrowed repository.
    #[must_use]
    pub const fn new(repo: &'a Repository) -> Self {
        Self { repo }
    }
}

impl SnapshotLoader for GitSnapshotLoader<'_> {
    /// Load the `(topic, cycle)` snapshot from `refs/umbod/snapshots/<topic>/<NNN>`.
    ///
    /// Missing refs are surfaced as [`anyhow::Error`] (the trait signature)
    /// rather than empty maps — the auto-flip caller probes for a prior
    /// cycle before reaching here, so a missing ref at this point is a
    /// genuine error.
    ///
    /// # Errors
    ///
    /// Returns `anyhow::Error` wrapping any [`GitOpsError`] from
    /// [`read_pi_snapshot`].
    fn load_snapshot(
        &self,
        topic: &str,
        cycle: u32,
    ) -> anyhow::Result<std::collections::HashMap<String, Vec<u8>>> {
        let entries = read_pi_snapshot(self.repo, topic, cycle)
            .map_err(|e| anyhow::anyhow!("snapshot load failed for {topic}/{cycle:03}: {e}"))?;
        let mut map = std::collections::HashMap::with_capacity(entries.len());
        for (path, bytes) in entries {
            // BORROW: file_name returns Option<&OsStr>; we drop entries
            // whose names aren't UTF-8 (the writer guarantees they are).
            if let Some(name) = path.file_name().and_then(|os| os.to_str()) {
                map.insert(name.to_owned(), bytes);
            }
        }
        Ok(map)
    }
}

// ===========================================================================
// Step 2b: Scoped working-tree commits
// ===========================================================================

/// Commit exactly `paths`' current working-tree contents onto `HEAD`,
/// then refresh the on-disk index so it matches the new `HEAD` tree
/// for those paths.
///
/// This is the single canonical implementation of a pattern that used
/// to be copied byte-for-byte across three call sites
/// (`commands/pi/init.rs`'s `stage_workdir_path` /
/// `commit_scaffold_on_main`, `commands/llm/inbox_ack.rs`'s
/// `overlay_path_into_scratch`, and `commands/pi/ack.rs`'s
/// `commit_pending_pi_edits`): build a commit tree from a scratch
/// [`git2::Index`] seeded from `HEAD`'s tree, overlay only the
/// caller-named paths, commit to `HEAD`, and refresh the repository's
/// on-disk index for exactly those paths.
///
/// Returns `Ok(None)` when `paths` is empty: no commit is created,
/// `HEAD` does not move, and the on-disk index is left completely
/// untouched. This is the "no pending edits" no-op path `umbod ack`
/// relies on.
///
/// # Scope discipline
///
/// The commit tree is built from a **fresh** `git2::Index::new()`
/// seeded via `read_tree(<HEAD's tree>)` — never from `repo.index()`.
/// Content the user already `git add`-ed for unrelated paths is
/// therefore invisible to this function and cannot ride into the
/// commit. On an empty repository (no `HEAD` yet) the scratch index
/// starts out empty and the overlaid `paths` become the commit's
/// entire tree.
///
/// A fresh `Index::new()` has no workdir association, so
/// `Index::add_path` does not work on it. Each path is instead staged
/// by reading its bytes from the working tree, writing a blob via
/// `repo.blob`, and constructing a `git2::IndexEntry` by hand — the
/// same mechanism the three copies this function replaces already
/// used.
///
/// # Index consistency
///
/// libgit2's [`Repository::commit`] — unlike porcelain `git commit` —
/// does **not** update the repository's on-disk index. Omitting the
/// post-commit refresh below is exactly the bug this function exists
/// to prevent: `commands/pi/ack.rs`'s prior copy of this pattern
/// skipped it, so after `umbod ack` the on-disk index kept pointing at
/// each PI file's pre-commit blob. `git status` then reported `MM` on
/// files whose working tree was byte-identical to the new `HEAD`, and
/// that phantom-dirty index tripped a dirty-tree gate that blocked the
/// next work cycle on a change that did not exist.
///
/// After the commit, this function loads `repo.index()` — the
/// on-disk index, deliberately not the scratch one above — and calls
/// `add_path` for each path in `paths` and no others, then writes it.
/// `add_path` rather than `add_all` preserves the same scope
/// discipline on the refresh side: unrelated entries the user had
/// already staged stay staged, untouched, and remain committable by a
/// later manual `git commit`. `add_path` re-reads the file from the
/// working tree — the same bytes the blob above was built from, since
/// nothing writes to these paths in between — which is desirable: it
/// stamps real `stat` data into the index entry so git does not need
/// to re-hash the file on the next `git status`.
///
/// # Missing paths
///
/// There is no per-path missing-file tolerance: if any path in
/// `paths` cannot be read from the working tree, the error propagates
/// and no commit is made. A caller that needs "missing path => skip"
/// semantics (e.g. `finish_cycle`'s roadmap-ref staging) must
/// pre-filter `paths` itself; silently swallowing a missing file here
/// would change that caller's behaviour.
///
/// # Errors
///
/// - [`GitOpsError::Invalid`] when `repo` has no workdir.
/// - [`GitOpsError::Io`] when a path in `paths` cannot be read from
///   the working tree.
/// - [`GitOpsError::Git`] for any libgit2 failure: scratch-index
///   creation or seeding, blob/tree/commit creation, or on-disk index
///   load/refresh/write.
pub fn commit_scoped(
    repo: &Repository,
    paths: &[PathBuf],
    sig: &git2::Signature<'_>,
    commit_type: CommitType,
    scope: &str,
    summary: &str,
) -> GitOpsResult<Option<Oid>> {
    if paths.is_empty() {
        return Ok(None);
    }

    let workdir = repo.workdir().ok_or_else(|| {
        GitOpsError::Invalid("repository has no workdir; cannot stage paths".to_owned())
    })?;

    // Scope discipline: seed from a FRESH scratch index, never from
    // `repo.index()`, so content the caller did not name cannot leak
    // into this commit's tree.
    let head_tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
    let mut scratch = git2::Index::new()?;
    if let Some(tree) = &head_tree {
        scratch.read_tree(tree)?;
    }
    for rel in paths {
        overlay_path_into_scratch(repo, &mut scratch, workdir, rel)?;
    }

    let tree_oid = scratch.write_tree_to(repo)?;
    let tree = repo.find_tree(tree_oid)?;

    let parent_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    // BORROW: collect a `Vec<&Commit>` so libgit2's `commit` API can
    // take a slice of borrows; the Vec drops at function exit.
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let message = format_message(commit_type, scope, summary);
    let oid = repo.commit(Some("HEAD"), sig, sig, &message, &tree, &parents)?;

    // THE CRITICAL STEP: refresh the on-disk index for exactly the
    // paths we just committed. `repo.commit()` does not touch it, so
    // skipping this leaves `git status` reporting phantom `MM` on
    // files that are actually byte-identical to the new HEAD — see
    // "Index consistency" above. `add_path`, not `add_all`: content
    // the user already staged for unrelated paths stays staged,
    // untouched.
    let mut on_disk_index = repo.index()?;
    for rel in paths {
        on_disk_index.add_path(rel)?;
    }
    on_disk_index.write()?;

    Ok(Some(oid))
}

/// Overlay one repo-relative path into `scratch`, reading its current
/// bytes from `workdir` and staging them via `repo.blob` + a manually
/// constructed [`git2::IndexEntry`].
///
/// A fresh `git2::Index::new()` has no workdir association, so
/// `Index::add_path` does not work on it — this is the workaround
/// [`commit_scoped`] shares with the three call sites it replaces.
/// Field values mirror those copies exactly: zeroed `ctime`/`mtime`/
/// `dev`/`ino`/`uid`/`gid`, regular-file `mode`, and no index flags.
fn overlay_path_into_scratch(
    repo: &Repository,
    scratch: &mut git2::Index,
    workdir: &Path,
    rel: &Path,
) -> GitOpsResult<()> {
    let abs = workdir.join(rel);
    let bytes = fs::read(&abs)?;
    let blob_oid = repo.blob(&bytes)?;
    // BORROW: `rel.to_string_lossy()` allocates only when the path
    // contains non-UTF-8 bytes; the resulting `Cow` is consumed
    // immediately into the entry's owned byte vec.
    let path_str = rel.to_string_lossy();
    // CAST: blob length on a sane filesystem fits in `u32` (this
    // helper is only ever used for short markdown/text PI and roadmap
    // files). A >4 GiB file would imply a bug elsewhere; truncation
    // here would silently mismatch the index entry's `file_size`
    // against the blob.
    #[allow(clippy::cast_possible_truncation)]
    let file_size = bytes.len() as u32;
    let entry = git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        // EXPLICIT: `0o100_644` is the canonical git mode for a
        // regular non-executable file blob.
        mode: 0o100_644,
        uid: 0,
        gid: 0,
        file_size,
        id: blob_oid,
        flags: 0,
        flags_extended: 0,
        path: path_str.as_bytes().to_vec(),
    };
    scratch.add(&entry)?;
    Ok(())
}

// ===========================================================================
// Step 2c: Single-file PI commits
// ===========================================================================

/// Commit one file to `HEAD` through [`commit_scoped`], using the PI
/// signature and the canonical commit message format.
///
/// This is the shared body of `commands/pi/state_change.rs`'s
/// `commit_state_change` and `commands/pi/priority.rs`'s
/// `commit_priority_change`, which were line-for-line identical apart
/// from two parameter names, their one-line summary computation, and
/// their trailing `.context(...)` string. `file_path` must be an
/// absolute path under `worktree_root` (it is `strip_prefix`-ed against
/// it, mirroring both originals); a path outside `worktree_root` is an
/// error, not silently tolerated.
///
/// The commit is built from a scratch index seeded from `HEAD`'s tree,
/// so a file the PI had already staged for an unrelated reason is
/// neither swept into this commit nor unstaged by it. (Until v0.11.0
/// this function staged through the on-disk index and wrote its whole
/// tree, which did sweep such files into the state-change commit.)
///
/// # Closure-shaped staging: considered and declined
///
/// The leaf spec asks whether the staging step should accept a
/// closure so `commands/llm/finish_cycle.rs`'s `commit_close_cycle`
/// (multi-file, roadmap-ref staging — out of scope for this campaign)
/// could become a third caller cheaply later. Declined: both real
/// callers stage exactly one already-known path with no caller-specific
/// staging logic, so a closure parameter would add an indirection layer
/// neither one needs today. `commit_close_cycle`'s multi-file staging
/// is different enough in shape (variable path count, different
/// missing-path tolerance — see [`commit_scoped`]'s "Missing paths"
/// section) that it would likely want `commit_scoped` or a dedicated
/// helper rather than a closure bolted onto this one. The simple
/// signature below keeps both real callers straightforward; revisit if
/// a third caller with genuinely matching semantics materialises.
///
/// # Errors
///
/// Callers that need to preserve a specific diagnostic (e.g.
/// `"failed to create state-change commit"` vs.
/// `"failed to create priority-change commit"`) should wrap the whole
/// call in their own `.with_context(...)` — this function does not take
/// a context-string parameter, so per-step diagnostics below (staging,
/// index write, tree write, commit) stay as the innermost frames of the
/// error chain and the caller's wrapped context becomes the outermost.
///
/// - [`anyhow::Error`] when `worktree_root` is not a git repository.
/// - [`anyhow::Error`] when `file_path` is not under `worktree_root`.
/// - [`anyhow::Error`] for any libgit2 failure: index load/stage/write,
///   tree write/lookup, signature resolution, or commit creation.
pub(crate) fn commit_single_file_change(
    worktree_root: &Path,
    slug: &str,
    file_path: &Path,
    commit_type: CommitType,
    summary: &str,
    author: Option<&AuthorOverride>,
) -> Result<()> {
    let repo = Repository::open(worktree_root).with_context(|| {
        format!(
            "failed to open worktree repo at `{}`",
            worktree_root.display()
        )
    })?;

    let rel = file_path.strip_prefix(worktree_root).map_err(|_| {
        anyhow::anyhow!(
            "path `{}` is not under worktree root `{}`",
            file_path.display(),
            worktree_root.display()
        )
    })?;

    let sig = crate::identity::pi_signature(&repo, author)?;

    let committed = commit_scoped(&repo, &[rel.to_path_buf()], &sig, commit_type, slug, summary)
        .with_context(|| format!("failed to commit `{}`", rel.display()))?;
    // EXPLICIT: `commit_scoped` returns `Ok(None)` only for an empty
    // path list, and this call always passes exactly one path.
    if committed.is_none() {
        anyhow::bail!("no commit was created for `{}`", rel.display());
    }
    Ok(())
}

// ===========================================================================
// Step 3: Cycle boundary tagging
// ===========================================================================

/// Tag-name format: `cycle/<slug>/<NNN>`.
#[must_use]
pub fn cycle_tag_name(slug: &str, cycle: u32) -> String {
    format!("cycle/{slug}/{cycle:03}")
}

/// Create a lightweight tag `cycle/<slug>/<NNN>` at `commit`.
///
/// Lightweight (not annotated) per design: replay-from-git semantics
/// only need a name → commit pointer, not a tagger signature.
///
/// # Errors
///
/// - [`GitOpsError::Invalid`] when the tag already exists. Callers that
///   want overwrite semantics must delete first; idempotent retry is a
///   protocol violation (a cycle's final commit must be unique).
/// - [`GitOpsError::Git`] for any libgit2 failure.
pub fn tag_cycle(repo: &Repository, slug: &str, cycle: u32, commit: Oid) -> GitOpsResult<()> {
    let name = cycle_tag_name(slug, cycle);
    // libgit2 returns a "reference already exists" error on duplicate tag
    // creation. We probe explicitly to surface a typed `Invalid` instead
    // of opaque libgit2 error text.
    let ref_path = format!("refs/tags/{name}");
    if repo.find_reference(&ref_path).is_ok() {
        return Err(GitOpsError::Invalid(format!(
            "cycle tag `{name}` already exists; cycles are append-only"
        )));
    }
    let object = repo.find_object(commit, Some(ObjectType::Commit))?;
    repo.tag_lightweight(&name, &object, false)?;
    Ok(())
}

/// Enumerate `(cycle_number, commit_oid)` pairs for `cycle/<slug>/*` tags.
///
/// Order is unspecified — callers should sort by cycle number if they
/// need deterministic output.
///
/// # Errors
///
/// - [`GitOpsError::Git`] for any libgit2 failure walking the tag namespace.
pub fn list_cycle_tags(repo: &Repository, slug: &str) -> GitOpsResult<Vec<(u32, Oid)>> {
    let prefix = format!("cycle/{slug}/");
    let names = repo.tag_names(Some(&format!("{prefix}*")))?;
    let mut out: Vec<(u32, Oid)> = Vec::new();
    for maybe_name in names.iter() {
        let Some(name) = maybe_name else { continue };
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Ok(n) = rest.parse::<u32>() else { continue };
        let ref_path = format!("refs/tags/{name}");
        let r = repo.find_reference(&ref_path)?;
        // Lightweight tag refs point directly at a commit OID; peel for
        // safety in case a future change promotes them to annotated.
        let target = r.peel(ObjectType::Commit)?.id();
        out.push((n, target));
    }
    Ok(out)
}

// ===========================================================================
// Step 3b: Cycle-boundary merge helper (`--no-ff` discipline)
// ===========================================================================

/// Caller knobs for [`merge_no_ff`].
///
/// `ff_when_possible == true` mirrors the shell-side `git merge --ff`
/// default: if the merge is a strict fast-forward (no divergence on the
/// `into` branch since the merge base), advance the ref without creating
/// a merge commit and return [`MergeOutcome::FastForwarded`]. When
/// `false`, the helper always materialises a merge commit, even when a
/// fast-forward would have sufficed — this mirrors `git merge --no-ff`
/// and is the discipline `umbod` enforces for cycle merges back to
/// `main` so each cycle is one inspectable merge in `main`'s log.
///
/// `commit_message_template` is the literal commit summary used when a
/// merge commit is created. The helper applies it verbatim — no
/// templating, no `format!` substitution — so callers compose the
/// final string. `None` falls back to `Merge <from> into <into>` (the
/// shape `git merge` would write by default).
#[derive(Debug, Clone, Default)]
pub struct MergeOptions {
    /// When `true`, take the fast-forward path if the merge analysis
    /// allows it; when `false`, force a merge commit (`--no-ff`).
    pub ff_when_possible: bool,
    /// Optional verbatim commit summary used when a merge commit is
    /// created. `None` → `Merge <from> into <into>`.
    pub commit_message_template: Option<String>,
}

/// Outcome of a successful [`merge_no_ff`] call.
///
/// A conflict is NOT one of these variants — conflicts surface as
/// [`Err`] with a [`MergeConflict`] payload so the caller can decide
/// the diagnostic shape (begin-cycle and finish-cycle map the path
/// list into different prose) and the [`crate::ux::error::UmbodError`]
/// envelope (both use `Conflict`, exit code `E_CONFLICT == 3`).
// EXHAUSTIVE: every success path the helper can take is one of these
// three. A new variant means a new merge policy (e.g. "octopus merge"),
// which is a protocol-visible change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeOutcome {
    /// The merge analysis reported fast-forward and the helper took it
    /// (only reachable when [`MergeOptions::ff_when_possible`] is `true`).
    /// The `into` branch ref and `HEAD` were advanced to the `from`
    /// commit; the working tree was checked out at the new tip.
    FastForwarded,
    /// A merge commit was created on the `into` branch with two parents
    /// (`into`'s prior tip first, then `from`'s tip). `oid` is the new
    /// commit. The working tree was checked out at the merge commit.
    MergeCommitMade {
        /// OID of the newly created merge commit.
        oid: Oid,
    },
    /// The `from` ref is already an ancestor of `into` (or equal). No
    /// ref movement, no commit, no working-tree change.
    NoOp,
}

/// Conflict descriptor returned by [`merge_no_ff`] when the in-memory
/// merge produces conflicting index entries.
///
/// `paths` is the list of file paths (POSIX-separator form) that
/// libgit2's merge layer flagged as having index-side conflicts. The
/// list is sorted and de-duplicated; callers can format it directly
/// into a user-facing diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    /// Conflict-marked paths, sorted, deduplicated, slash-normalised.
    pub paths: Vec<PathBuf>,
}

impl std::fmt::Display for MergeConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.paths.is_empty() {
            return write!(f, "merge conflict (no paths reported)");
        }
        let joined = self
            .paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        write!(f, "merge conflict on: {joined}")
    }
}

impl std::error::Error for MergeConflict {}

/// Result of [`merge_no_ff`] — either an outcome variant or a typed
/// [`MergeConflict`] the caller can map onto a `UmbodError::Conflict`
/// diagnostic.
///
/// Non-conflict libgit2 failures (a missing branch ref, an unborn
/// `HEAD`, etc.) come back through the outer `Result`'s `Err` arm as
/// [`anyhow::Error`] via the function signature.
pub type MergeNoFfResult = std::result::Result<MergeOutcome, MergeConflict>;

/// Merge `from_ref` into `into_branch` without auto-resolving conflicts.
///
/// `from_ref` is any commit-ish (typically a branch shorthand like
/// `"main"`); `into_branch` is a local branch name like `"topic/foo"`.
/// The helper:
///
/// 1. Resolves both endpoints to commits.
/// 2. Runs `merge_analysis` to choose between fast-forward, real merge,
///    or no-op (already up-to-date).
/// 3. On fast-forward path AND `options.ff_when_possible == true`:
///    advances `refs/heads/<into_branch>` to the `from` commit.
/// 4. Otherwise computes the in-memory merge of the two trees against
///    their merge base. Conflicts → [`Err(MergeConflict { paths })`]
///    with no ref/working-tree mutation. Clean merge → writes the merge
///    tree, creates a 2-parent commit on `into_branch` and advances the
///    ref.
///
/// When HEAD is on `into_branch` (checked before either arm), the new
/// tree is also checked out into the worktree: the helper first refuses
/// if the tracked tree has uncommitted changes, then checks the tree out
/// with a safe (non-force) checkout while HEAD still names the old tip,
/// and only then moves the ref. When HEAD is elsewhere, only the ref
/// moves; HEAD, index and worktree are never touched.
///
/// 5. On `MergeAnalysis::ANALYSIS_UP_TO_DATE` returns
///    [`MergeOutcome::NoOp`] without touching anything.
///
/// The helper is the single implementation of `--no-ff` merge for
/// `umbod`; `begin-cycle` calls it with `ff_when_possible = true`
/// (carrying PI activity onto the topic branch), `finish-cycle` calls
/// it with `ff_when_possible = false` (forcing a merge commit on
/// `main`).
///
/// `sig` is used as both the author and committer on any merge commit
/// produced. Callers resolve this once — typically via
/// [`crate::identity::agent_signature`] — and pass a shared borrow so
/// the attribution is consistent across all commit sites in a single
/// command invocation.
///
/// # Errors
///
/// - [`UmbodError::Refused`] (in the outer [`anyhow::Error`]) when
///   `into_branch` is checked out in another worktree (the refusal names
///   its path), or when HEAD
///   is on `into_branch` and the tracked tree has uncommitted changes,
///   or when the safe checkout of the new tree meets a conflicting local
///   file. The ref is unmoved in both cases.
/// - [`anyhow::Error`] when a branch ref cannot be resolved, `HEAD`
///   is unborn, or any libgit2 step (tree write, commit, checkout)
///   fails. Conflicts are NOT routed here — they come back through the
///   inner `Result`'s [`MergeConflict`] arm.
pub fn merge_no_ff(
    repo: &Repository,
    from_ref: &str,
    into_branch: &str,
    options: MergeOptions,
    sig: &git2::Signature<'_>,
) -> Result<MergeNoFfResult> {
    let from_commit = repo
        .revparse_single(from_ref)
        .with_context(|| format!("cannot resolve merge source `{from_ref}`"))?
        .peel_to_commit()
        .with_context(|| format!("`{from_ref}` does not peel to a commit"))?;

    let into_ref_name = format!("refs/heads/{into_branch}");
    let into_commit = repo
        .find_reference(&into_ref_name)
        .with_context(|| format!("cannot resolve merge target branch `{into_branch}`"))?
        .peel_to_commit()
        .with_context(|| {
            format!("merge target ref `{into_ref_name}` does not peel to a commit")
        })?;

    // Fast-path the "already merged" case: `from` is an ancestor of
    // `into` (or equal). `graph_descendant_of` returns true iff its
    // first arg is a *strict* descendant of the second; equality and
    // ancestry are detected together via `merge_base`.
    if from_commit.id() == into_commit.id()
        || repo.graph_descendant_of(into_commit.id(), from_commit.id())?
    {
        return Ok(Ok(MergeOutcome::NoOp));
    }

    // HEAD on `into`: the move below rewrites this worktree, so it must be
    // gated first. Computed once; only reached when the result is not NoOp.
    let head_on_into = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_owned))
        .as_deref()
        == Some(into_branch);
    if head_on_into {
        refuse_if_tracked_tree_dirty(repo, into_branch)?;
    } else if let Some(path) = branch_checked_out_elsewhere(repo, into_branch)? {
        // `into` is not HEAD here, but another worktree holds it: moving
        // the ref would leave that worktree's index and files stale.
        return Err(UmbodError::Refused(format!(
            "`{into_branch}` is checked out in another worktree at `{}`",
            path.display()
        ))
        .into());
    }

    // Fast-forward path: `into` is a strict ancestor of `from` AND the
    // caller opted in. Otherwise we materialise a merge commit.
    let into_is_ancestor =
        repo.graph_descendant_of(from_commit.id(), into_commit.id())?;
    if options.ff_when_possible && into_is_ancestor {
        // Only touch the worktree if HEAD is on the into branch (the
        // typical case for begin-cycle / finish-cycle). When HEAD is
        // elsewhere the ref alone moves and the caller re-aligns.
        if head_on_into {
            // Check the new tree out BEFORE moving the ref, while HEAD
            // still names the old tip: `safe()` diffs against that
            // baseline, so unmodified files are updated or removed, and
            // anything that would clobber local state fails here, with
            // the ref still unmoved. The tracked tree was verified clean
            // just above; untracked files that collide with the new tree
            // make the checkout fail instead of being overwritten.
            checkout_new_tree_safely(repo, from_commit.as_object(), into_branch)?;
        }
        let mut into_ref = repo.find_reference(&into_ref_name)?;
        into_ref.set_target(
            from_commit.id(),
            &format!("umbod: fast-forward {into_branch} to {from_ref}"),
        )?;
        return Ok(Ok(MergeOutcome::FastForwarded));
    }

    // Merge-commit path: compute the in-memory merge against the merge
    // base. If conflicted, surface paths and bail without mutation.
    let mut merged_index = repo
        .merge_commits(&into_commit, &from_commit, None)
        .with_context(|| {
            format!(
                "in-memory merge of `{from_ref}` into `{into_branch}` failed"
            )
        })?;
    if merged_index.has_conflicts() {
        let mut paths: Vec<PathBuf> = Vec::new();
        for entry in merged_index.conflicts()?.flatten() {
            // libgit2 surfaces conflicts as `(ancestor, our, their)`
            // index-entry triples; any of the three may be `None`
            // (added/deleted). We collect the path from whichever side
            // populated it, preferring `our` then `their` then `ancestor`
            // for a stable diagnostic shape.
            let path_bytes = entry
                .our
                .as_ref()
                .map(|e| e.path.clone())
                .or_else(|| entry.their.as_ref().map(|e| e.path.clone()))
                .or_else(|| entry.ancestor.as_ref().map(|e| e.path.clone()));
            if let Some(bytes) = path_bytes {
                // CAST: the bytes are a libgit2 path (POSIX-form); we
                // decode as UTF-8 and fall back to lossy on malformed
                // input. Path components in our repos are always UTF-8.
                let s = String::from_utf8_lossy(&bytes).into_owned();
                paths.push(PathBuf::from(s.replace('\\', "/")));
            }
        }
        paths.sort();
        paths.dedup();
        return Ok(Err(MergeConflict { paths }));
    }

    // Clean merge: write the tree, create the 2-parent merge commit
    // on `into_branch`, then realign HEAD + worktree if we are on it.
    let tree_oid = merged_index
        .write_tree_to(repo)
        .with_context(|| "failed to write merged tree")?;
    let tree = repo
        .find_tree(tree_oid)
        .with_context(|| "failed to look up merged tree")?;

    let summary = options
        .commit_message_template
        .clone()
        .unwrap_or_else(|| format!("Merge {from_ref} into {into_branch}"));
    let commit_oid = repo
        .commit(
            None, // We update the ref explicitly below to bypass HEAD races.
            sig,
            sig,
            &summary,
            &tree,
            &[&into_commit, &from_commit],
        )
        .with_context(|| "failed to create merge commit")?;

    // Same order as the fast-forward arm: new tree into the worktree first
    // (HEAD still at the old tip), then the ref.
    if head_on_into {
        checkout_new_tree_safely(repo, tree.as_object(), into_branch)?;
    }
    let mut into_ref = repo.find_reference(&into_ref_name)?;
    into_ref.set_target(
        commit_oid,
        &format!("umbod: merge {from_ref} into {into_branch}"),
    )?;

    Ok(Ok(MergeOutcome::MergeCommitMade { oid: commit_oid }))
}

/// Resolve the common git directory of `repo`, canonicalized.
///
/// For the primary worktree this is `repo.path()`; for a linked worktree
/// `repo.path()` is `<common>/worktrees/<name>/` and the `commondir` file
/// in it names `<common>` (relative to that directory).
fn common_git_dir(repo: &Repository) -> Result<PathBuf> {
    let git_dir = repo.path();
    if !repo.is_worktree() {
        return fs::canonicalize(git_dir)
            .with_context(|| format!("cannot resolve git dir `{}`", git_dir.display()));
    }
    let raw = fs::read_to_string(git_dir.join("commondir"))
        .with_context(|| format!("cannot read `commondir` in `{}`", git_dir.display()))?;
    fs::canonicalize(git_dir.join(raw.trim()))
        .with_context(|| format!("cannot resolve common git dir from `{}`", git_dir.display()))
}

/// Working directory of another worktree of `repo` that has `branch`
/// checked out, if any.
///
/// libgit2 (git2 0.18) exposes no "is this branch checked out" query, so
/// this reads the `HEAD` file of the primary worktree
/// (`<common>/HEAD`) and of every linked worktree
/// (`<common>/worktrees/<name>/HEAD`) and looks for a symbolic
/// `refs/heads/<branch>`. The worktree `repo` itself is skipped, compared
/// by canonicalized git dir (macOS `/var` vs `/private/var`). Linked
/// worktrees whose directory no longer exists are stale registrations and
/// are ignored; an unreadable `HEAD` or `gitdir` file is skipped, never a
/// match. The returned path is canonicalized.
///
/// # Errors
///
/// [`anyhow::Error`] when the git directory of `repo` itself cannot be
/// resolved.
pub(crate) fn branch_checked_out_elsewhere(
    repo: &Repository,
    branch: &str,
) -> Result<Option<PathBuf>> {
    let wanted = format!("ref: refs/heads/{branch}");
    let holds_branch = |head_file: &Path| -> bool {
        fs::read_to_string(head_file).is_ok_and(|text| text.trim() == wanted)
    };
    let own_git_dir = fs::canonicalize(repo.path())
        .with_context(|| format!("cannot resolve git dir `{}`", repo.path().display()))?;
    let common = common_git_dir(repo)?;

    // The primary worktree. A bare repository has no checkout to protect.
    if common != own_git_dir && holds_branch(&common.join("HEAD")) {
        if let Some(workdir) = Repository::open(&common)
            .ok()
            .and_then(|primary| primary.workdir().map(Path::to_path_buf))
        {
            if let Ok(workdir) = fs::canonicalize(workdir) {
                return Ok(Some(workdir));
            }
        }
    }

    // Linked worktrees, in a stable order.
    let Ok(entries) = fs::read_dir(common.join("worktrees")) else {
        return Ok(None);
    };
    let mut admin_dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    admin_dirs.sort();
    for admin in admin_dirs {
        let Ok(admin_canon) = fs::canonicalize(&admin) else {
            continue;
        };
        if admin_canon == own_git_dir || !holds_branch(&admin.join("HEAD")) {
            continue;
        }
        // `gitdir` holds `<worktree>/.git`; it may be relative to `admin`.
        let Ok(gitdir_text) = fs::read_to_string(admin.join("gitdir")) else {
            continue;
        };
        let dot_git = admin.join(gitdir_text.trim());
        let Some(workdir) = dot_git.parent().and_then(|p| fs::canonicalize(p).ok()) else {
            continue;
        };
        return Ok(Some(workdir));
    }
    Ok(None)
}

/// Refuse (outer `Err`, [`UmbodError::Refused`]) when `repo` has uncommitted
/// tracked changes that moving `branch` would overwrite.
///
/// The text is facts only: which branch, and which paths.
fn refuse_if_tracked_tree_dirty(repo: &Repository, branch: &str) -> Result<()> {
    let paths = tracked_dirty_paths(repo)
        .with_context(|| "could not read repository status before moving a branch")?;
    if paths.is_empty() {
        return Ok(());
    }
    Err(UmbodError::Refused(format!(
        "`{branch}` is checked out here and has uncommitted tracked changes in: {}",
        describe_paths(&paths)
    ))
    .into())
}

/// Join `paths` with `, ` for a refusal text, listing at most 20 and
/// counting the rest.
pub(crate) fn describe_paths(paths: &[String]) -> String {
    /// Cap on how many paths a refusal text lists.
    const MAX_LISTED: usize = 20;
    let listed = paths
        .iter()
        .take(MAX_LISTED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    match paths.len().saturating_sub(MAX_LISTED) {
        0 => listed,
        more => format!("{listed} (and {more} more)"),
    }
}

/// Check `target` out into the worktree with `CheckoutBuilder::safe()`.
///
/// Used by [`merge_no_ff`] while HEAD still points at the old tip, so the
/// caller can move the ref only after the worktree switch succeeded, and
/// by [`checkout_branch`] before it moves HEAD.
///
/// A libgit2 checkout conflict (an untracked or modified file in the way)
/// is a refusal ([`UmbodError::Refused`], exit 7) naming the colliding
/// paths; nothing was written. Any other failure is a plain libgit2 error.
fn checkout_new_tree_safely(
    repo: &Repository,
    target: &git2::Object<'_>,
    branch: &str,
) -> Result<()> {
    let mut colliding: Vec<String> = Vec::new();
    let result = {
        let mut co = git2::build::CheckoutBuilder::new();
        co.safe();
        co.notify_on(git2::CheckoutNotificationType::CONFLICT);
        co.notify(|_kind, path, _baseline, _target, _workdir| {
            if let Some(p) = path {
                // BORROW: libgit2 lends `path` for the callback only; copy it.
                colliding.push(p.to_string_lossy().into_owned());
            }
            true
        });
        repo.checkout_tree(target, Some(&mut co))
    };
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.code() == ErrorCode::Conflict => {
            let named = if colliding.is_empty() {
                e.message().to_owned()
            } else {
                describe_paths(&colliding)
            };
            Err(UmbodError::Refused(format!(
                "checking out `{branch}` would overwrite local files: {named}"
            ))
            .into())
        }
        Err(e) => Err(anyhow::Error::new(e)
            .context(format!("checkout of `{branch}` failed"))),
    }
}

// ===========================================================================
// Step 4: Pre-commit hook installer
// ===========================================================================

/// Sentinel comment line that marks a hook as umbod-managed.
///
/// Re-runs of [`install_precommit_hook`] detect this exact line in the
/// existing hook file and skip rewriting; absence of the line means the
/// PI authored the hook by hand and we must not stomp it.
pub const HOOK_SENTINEL: &str = "# umbod-managed";

/// Hook script body installed at `.git/hooks/pre-commit`.
///
/// `set -e` so any failure aborts the commit. `exec` replaces the shell
/// with `umbod validate` so its exit status is the hook's exit status
/// (no shell wrapping noise in `git commit` output).
const HOOK_BODY: &str = "#!/usr/bin/env bash
# umbod-managed
set -e
exec umbod validate
";

/// Outcome of an [`install_precommit_hook`] call.
///
/// Distinguishes idempotent re-run (`Already`), conflict with a foreign
/// hook (`ConflictRequiresForce`), and successful write (`Installed`,
/// `Overwritten`). The CLI surface maps these to exit codes / messages.
// EXHAUSTIVE: each variant is a specific user-visible outcome. Adding a
// new variant means a new hook policy (e.g. "merged with foreign hook")
// — a protocol-visible change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookInstallResult {
    /// Hook did not exist; we wrote it fresh.
    Installed,
    /// Hook existed with the `# umbod-managed` sentinel; we left it alone.
    Already,
    /// Hook existed without the sentinel and `force == false`. Caller
    /// must back up the hook (or pass `force == true`) before retry.
    ConflictRequiresForce,
    /// Hook existed without the sentinel and `force == true`. We
    /// overwrote it; caller is responsible for warning the PI in
    /// the surrounding log.
    Overwritten,
}

/// Install or refresh `<project_root>/.git/hooks/pre-commit`.
///
/// Behaviour matrix:
///
/// | Existing hook file | `force` | Outcome |
/// |---|---|---|
/// | absent | * | [`HookInstallResult::Installed`] |
/// | present, contains `# umbod-managed` | * | [`HookInstallResult::Already`] (no write) |
/// | present, no sentinel | `false` | [`HookInstallResult::ConflictRequiresForce`] (no write) |
/// | present, no sentinel | `true` | [`HookInstallResult::Overwritten`] |
///
/// On Unix the file is written with mode `0o755` so git treats it as
/// executable. On non-Unix (e.g. Windows) we rely on git's filesystem
/// detection — the file extension and shebang line still drive the
/// `git/sh.exe` interpreter path on Git for Windows.
///
/// # Errors
///
/// - [`GitOpsError::Io`] for any read/create/write failure on the hook
///   path or its parent directory.
/// - [`GitOpsError::Invalid`] when `project_root` does not contain a
///   `.git/` directory or file.
pub fn install_precommit_hook(
    project_root: &Path,
    force: bool,
) -> GitOpsResult<HookInstallResult> {
    let hooks_dir = resolve_hooks_dir(project_root)?;
    fs::create_dir_all(&hooks_dir)?;
    let hook_path = hooks_dir.join("pre-commit");

    if hook_path.exists() {
        // BORROW: read the file once for sentinel inspection. Hook scripts
        // are tiny (<1 KiB typically), so a full read is cheaper than
        // streaming line-wise.
        let existing = fs::read_to_string(&hook_path)?;
        if existing.lines().any(|l| l.trim() == HOOK_SENTINEL) {
            return Ok(HookInstallResult::Already);
        }
        if !force {
            return Ok(HookInstallResult::ConflictRequiresForce);
        }
        write_hook(&hook_path)?;
        return Ok(HookInstallResult::Overwritten);
    }

    write_hook(&hook_path)?;
    Ok(HookInstallResult::Installed)
}

/// Resolve the hooks directory for `project_root`.
///
/// Most repos have `<project_root>/.git/hooks/`. Worktrees and
/// `gitdir`-redirected repos have a `.git` *file* whose first line is
/// `gitdir: <path>`; we honour that redirection so installing the hook
/// in a worktree's `project_root` still lands in the main repo's hooks
/// directory (where the hook actually fires).
fn resolve_hooks_dir(project_root: &Path) -> GitOpsResult<PathBuf> {
    let dot_git = project_root.join(".git");
    let metadata = fs::metadata(&dot_git).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            GitOpsError::Invalid(format!(
                "no .git entry at `{}`; not a git repository",
                project_root.display()
            ))
        } else {
            GitOpsError::Io(e)
        }
    })?;
    if metadata.is_dir() {
        return Ok(dot_git.join("hooks"));
    }
    // .git is a file (worktree or submodule) — resolve `gitdir:` line.
    let body = fs::read_to_string(&dot_git)?;
    let gitdir_line = body
        .lines()
        .find_map(|l| l.strip_prefix("gitdir:"))
        .ok_or_else(|| {
            GitOpsError::Invalid(format!(
                "`{}` exists but has no gitdir: line",
                dot_git.display()
            ))
        })?;
    let resolved = PathBuf::from(gitdir_line.trim());
    let absolute = if resolved.is_absolute() {
        resolved
    } else {
        project_root.join(resolved)
    };
    Ok(absolute.join("hooks"))
}

/// Write the hook body to `path` and chmod 0755 on Unix.
fn write_hook(path: &Path) -> GitOpsResult<()> {
    let mut f = fs::File::create(path)?;
    f.write_all(HOOK_BODY.as_bytes())?;
    f.sync_all()?;
    drop(f);
    set_executable(path)?;
    Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path) -> GitOpsResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut perms = fs::metadata(path)?.permissions();
    // CAST: 0o755 is a fixed POSIX file-mode constant (rwxr-xr-x); not
    // arithmetic, so no truncation/lossless concerns.
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> GitOpsResult<()> {
    // EXPLICIT: deliberate no-op. On non-Unix git relies on the file's
    // `.sh` shebang and Git for Windows' shim layer; there is no chmod
    // bit to set. Surfacing this as a NotSupported error would block
    // Windows users from installing the hook at all.
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use git2::Repository;
    use tempfile::tempdir;

    use super::{
        commit_scoped, commit_single_file_change, open_repo_on_working_branch,
        try_assert_working_branch, working_branch,
    };
    use crate::commits::{format_message, CommitType};
    use crate::identity::AuthorOverride;
    use crate::ux::error::UmbodError;

    /// Initialise a fresh git repo in `dir` with one commit. Configures
    /// local `user.name`/`user.email` so libgit2 `commit()` succeeds without
    /// relying on the host's global git config.
    fn init_bare_repo(dir: &Path) -> Repository {
        let repo = Repository::init(dir).expect("init");
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
        drop(cfg);
        // Plant an initial commit so HEAD is born (required for branch ops).
        // Scope the tree/index borrows so they drop before `repo` is moved.
        {
            fs::write(dir.join("README.md"), "init\n").unwrap();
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

    #[test]
    fn working_branch_defaults_to_main() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        assert_eq!(working_branch(&repo), "main");
    }

    #[test]
    fn working_branch_reads_config() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        repo.config()
            .unwrap()
            .set_str("umbod.pi.branch", "dev")
            .unwrap();
        assert_eq!(working_branch(&repo), "dev");
    }

    /// Look up `rel`'s blob `Oid` on the `HEAD` tree, in the on-disk
    /// index (stage 0), and in the current working tree (hashed
    /// on-the-fly, not written to the odb as a new object — content
    /// hashing is idempotent so this is safe to call for diagnostics
    /// only). Any leg that does not resolve is `None`.
    ///
    /// This head/index/worktree triple is the decomposition that
    /// distinguishes a phantom-stale index (head == worktree, index
    /// differs — the bug `commit_scoped`'s refresh step exists to
    /// prevent) from a genuine edit (all three differ). A bare
    /// `assert!(statuses.is_empty())` failure gives no way to tell
    /// those apart.
    fn oid_triple(
        repo: &Repository,
        workdir: &Path,
        rel: &Path,
    ) -> (Option<git2::Oid>, Option<git2::Oid>, Option<git2::Oid>) {
        let head_oid = repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_tree().ok())
            .and_then(|t| t.get_path(rel).ok().map(|e| e.id()));
        let index_oid = repo
            .index()
            .ok()
            .and_then(|idx| idx.get_path(rel, 0))
            .map(|e| e.id);
        let worktree_oid = fs::read(workdir.join(rel))
            .ok()
            .and_then(|bytes| repo.blob(&bytes).ok());
        (head_oid, index_oid, worktree_oid)
    }

    /// Regression guard for the `umbod ack` bug: after `commit_scoped`
    /// commits a modified tracked file, `repo.statuses()` (tracked
    /// changes only) must be empty. Before the post-commit index
    /// refresh existed, the on-disk index still pointed at the
    /// pre-commit blob and this assertion would fail with `MM`.
    #[test]
    fn commit_scoped_leaves_index_consistent_with_head() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let workdir = repo.workdir().unwrap().to_path_buf();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let rel = PathBuf::from("README.md");

        // Edit the tracked file directly on disk, like an agent
        // editing a PI file, without touching the on-disk index.
        fs::write(workdir.join(&rel), "updated\n").unwrap();

        let oid = commit_scoped(
            &repo,
            std::slice::from_ref(&rel),
            &sig,
            CommitType::Chore,
            "test-topic",
            "update readme",
        )
        .expect("commit_scoped should succeed")
        .expect("non-empty paths must yield Some(oid)");
        assert_ne!(oid, git2::Oid::zero());

        let mut opts = git2::StatusOptions::new();
        opts.include_untracked(false).include_ignored(false);
        let statuses = repo.statuses(Some(&mut opts)).unwrap();
        if !statuses.is_empty() {
            let (head, index, worktree) = oid_triple(&repo, &workdir, &rel);
            panic!(
                "expected a clean tracked-file status after commit_scoped, found \
                 {} entries; path=`{}` head={head:?} index={index:?} worktree={worktree:?}",
                statuses.len(),
                rel.display(),
            );
        }
    }

    /// Scope discipline: an unrelated file already staged in the
    /// on-disk index must (a) not appear in `commit_scoped`'s commit
    /// tree, and (b) keep its staged index entry — same blob, still
    /// staged — after the call.
    #[test]
    fn commit_scoped_does_not_leak_unrelated_staged_content() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let workdir = repo.workdir().unwrap().to_path_buf();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();

        // Stage an unrelated new file in the on-disk index, as if the
        // PI had already run `git add draft.md`, but never pass it to
        // `commit_scoped`.
        fs::write(workdir.join("draft.md"), "unrelated draft\n").unwrap();
        {
            let mut idx = repo.index().unwrap();
            idx.add_path(Path::new("draft.md")).unwrap();
            idx.write().unwrap();
        }
        let staged_oid_before = repo
            .index()
            .unwrap()
            .get_path(Path::new("draft.md"), 0)
            .expect("draft.md must be staged")
            .id;

        fs::write(workdir.join("README.md"), "scoped update\n").unwrap();
        let oid = commit_scoped(
            &repo,
            &[PathBuf::from("README.md")],
            &sig,
            CommitType::Chore,
            "test-topic",
            "update readme only",
        )
        .unwrap()
        .unwrap();

        let commit = repo.find_commit(oid).unwrap();
        let tree = commit.tree().unwrap();
        assert!(
            tree.get_path(Path::new("draft.md")).is_err(),
            "commit_scoped must not leak unrelated staged content into the commit tree"
        );

        let staged_oid_after = repo
            .index()
            .unwrap()
            .get_path(Path::new("draft.md"), 0)
            .expect("draft.md must remain staged after commit_scoped")
            .id;
        assert_eq!(
            staged_oid_before, staged_oid_after,
            "commit_scoped's on-disk index refresh must not disturb unrelated staged entries"
        );
    }

    /// Empty `paths` is a documented no-op: `Ok(None)`, `HEAD` unmoved.
    #[test]
    fn commit_scoped_empty_paths_is_noop() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let head_before = repo.head().unwrap().target().unwrap();

        let result = commit_scoped(&repo, &[], &sig, CommitType::Chore, "test-topic", "noop");
        assert!(
            matches!(result, Ok(None)),
            "empty paths must return Ok(None), got {result:?}"
        );

        let head_after = repo.head().unwrap().target().unwrap();
        assert_eq!(head_before, head_after, "HEAD must not move on empty paths");
    }

    /// A path that cannot be read from the working tree must propagate
    /// as `Err`, never panic and never silently skip.
    #[test]
    fn commit_scoped_missing_path_errors_without_panicking() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();

        let result = commit_scoped(
            &repo,
            &[PathBuf::from("does-not-exist.md")],
            &sig,
            CommitType::Chore,
            "test-topic",
            "should fail",
        );
        assert!(
            result.is_err(),
            "a missing path must surface as Err, not panic or silently skip"
        );
    }

    /// On an empty repository (no `HEAD` yet), `commit_scoped` must
    /// produce a parentless commit whose tree is exactly the overlaid
    /// paths — the scratch index starts empty rather than seeded.
    #[test]
    fn commit_scoped_on_empty_repo_makes_parentless_commit() {
        let dir = tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
        drop(cfg);

        fs::write(dir.path().join("FIRST.md"), "first content\n").unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();

        let oid = commit_scoped(
            &repo,
            &[PathBuf::from("FIRST.md")],
            &sig,
            CommitType::Chore,
            "test-topic",
            "first commit",
        )
        .unwrap()
        .expect("non-empty paths must yield Some(oid) even on an empty repo");

        let commit = repo.find_commit(oid).unwrap();
        assert_eq!(
            commit.parent_count(),
            0,
            "the first commit_scoped commit on an empty repo must be parentless"
        );

        let tree = commit.tree().unwrap();
        assert_eq!(
            tree.len(),
            1,
            "tree must contain exactly the one overlaid path, nothing seeded"
        );
        assert!(tree.get_path(Path::new("FIRST.md")).is_ok());
    }

    /// `open_repo_on_working_branch` must succeed and hand back a repo
    /// whose `HEAD` is on the configured working branch, when that is
    /// already true.
    ///
    /// The working-branch config is pinned to `HEAD`'s actual shorthand
    /// (rather than assumed to be `"main"`) so this test does not
    /// depend on the host's `init.defaultBranch` setting.
    #[test]
    fn open_repo_on_working_branch_ok_on_pi_branch() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let branch_name = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.config()
            .unwrap()
            .set_str("umbod.pi.branch", &branch_name)
            .unwrap();
        drop(repo);

        let opened = open_repo_on_working_branch(dir.path())
            .expect("must succeed when HEAD is already on the configured working branch");
        let actual = opened.head().unwrap().shorthand().unwrap().to_owned();
        assert_eq!(
            actual, branch_name,
            "the returned repo's HEAD must be the working branch"
        );
    }

    /// `open_repo_on_working_branch` must refuse — via a typed
    /// [`UmbodError::Refused`], not a generic error — when `HEAD` is on
    /// a branch other than the configured working branch.
    #[test]
    fn open_repo_on_working_branch_refuses_off_branch() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let main_branch = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.config()
            .unwrap()
            .set_str("umbod.pi.branch", &main_branch)
            .unwrap();

        // Create and check out a branch that is NOT the configured
        // working branch. Scoped so the `Commit` borrow drops before
        // `repo` is moved into `drop` below.
        {
            let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
            repo.branch("topic/other", &head_commit, false).unwrap();
        }
        repo.set_head("refs/heads/topic/other").unwrap();
        let mut co = git2::build::CheckoutBuilder::new();
        co.force();
        repo.checkout_head(Some(&mut co)).unwrap();
        drop(repo);

        let Err(err) = open_repo_on_working_branch(dir.path()) else {
            panic!("must refuse when HEAD is off the configured working branch");
        };
        let umbod_err = err
            .downcast_ref::<UmbodError>()
            .expect("the refusal must be a typed UmbodError, not an opaque anyhow error");
        assert!(
            matches!(umbod_err, UmbodError::Refused(_)),
            "off-branch refusal must be UmbodError::Refused, got {umbod_err:?}"
        );
    }

    /// `try_assert_working_branch` must tolerate a directory that is
    /// not a git repository at all — the `commands/pi/ack.rs` shape
    /// this function exists for, exercised against synthetic-topic
    /// tempdirs with no `.git`.
    #[test]
    fn try_assert_working_branch_tolerates_non_git_dir() {
        let dir = tempdir().unwrap();
        // Deliberately no `Repository::init` here.
        let result = try_assert_working_branch(dir.path());
        assert!(
            result.is_ok(),
            "a non-git directory must be tolerated (no repo, no gate to enforce), got {result:?}"
        );
    }

    /// `try_assert_working_branch` must still REFUSE — via a typed
    /// [`UmbodError::Refused`] — when `root` opens as a REAL git
    /// repository whose `HEAD` is on a branch other than the configured
    /// working branch. The tolerance this function exists for
    /// (`ack.rs`'s non-git-tempdir tests) covers only the "no repo at
    /// all" case.
    ///
    /// This is the dangerous direction the shipped suite had no
    /// coverage for: every `cmd_ack.rs` test runs via
    /// `scaffold_topic_on_main`, i.e. always on the correct branch, so
    /// before this test the only evidence that `ack`'s tolerant path
    /// still enforces the gate on a real off-branch repo was a
    /// verifier's throwaway probe during the `git_ops_shared_helpers`
    /// leaf's review, never a test that ships with the suite. A
    /// tolerant open that swallowed the refusal too (not just the
    /// missing-repo case) would silently disable the gate, and the
    /// suite would not have noticed.
    #[test]
    fn try_assert_working_branch_refuses_on_wrong_branch() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let main_branch = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.config()
            .unwrap()
            .set_str("umbod.pi.branch", &main_branch)
            .unwrap();

        // Create and check out a branch that is NOT the configured
        // working branch. Scoped so the `Commit` borrow drops before
        // `repo` is moved into `drop` below.
        {
            let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
            repo.branch("topic/other", &head_commit, false).unwrap();
        }
        repo.set_head("refs/heads/topic/other").unwrap();
        let mut co = git2::build::CheckoutBuilder::new();
        co.force();
        repo.checkout_head(Some(&mut co)).unwrap();
        drop(repo);

        let Err(err) = try_assert_working_branch(dir.path()) else {
            panic!("must refuse when a real repo's HEAD is off the configured working branch");
        };
        let umbod_err = err
            .downcast_ref::<UmbodError>()
            .expect("the refusal must be a typed UmbodError, not an opaque anyhow error");
        assert!(
            matches!(umbod_err, UmbodError::Refused(_)),
            "off-branch refusal must be UmbodError::Refused, got {umbod_err:?}"
        );
    }

    /// `commit_single_file_change` must move `HEAD` to a new one-parent
    /// commit whose message matches [`format_message`]'s output exactly
    /// and whose tree contains the named path — and ONLY the named path:
    /// a file the PI had already staged for an unrelated reason must stay
    /// out of the commit and stay staged.
    #[test]
    fn commit_single_file_change_writes_one_commit() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let workdir = repo.workdir().unwrap().to_path_buf();
        let head_before = repo.head().unwrap().target().unwrap();
        fs::write(workdir.join("DRAFT.md"), "unrelated draft\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("DRAFT.md")).unwrap();
        index.write().unwrap();
        drop(index);
        drop(repo);

        let file_path = workdir.join("NOTES.md");
        fs::write(&file_path, "some notes\n").unwrap();

        commit_single_file_change(
            &workdir,
            "test-topic",
            &file_path,
            CommitType::Chore,
            "add notes",
            None,
        )
        .expect("commit_single_file_change should succeed");

        let repo = Repository::open(&workdir).unwrap();
        let head_after = repo.head().unwrap().target().unwrap();
        assert_ne!(head_before, head_after, "HEAD must move to a new commit");

        let commit = repo.find_commit(head_after).unwrap();
        assert_eq!(
            commit.parent_count(),
            1,
            "the new commit must have exactly one parent (the prior HEAD)"
        );
        assert_eq!(commit.parent_id(0).unwrap(), head_before);

        let expected_message = format_message(CommitType::Chore, "test-topic", "add notes");
        assert_eq!(
            commit.message().unwrap(),
            expected_message,
            "commit message must match format_message's output exactly"
        );

        let tree = commit.tree().unwrap();
        assert!(
            tree.get_path(Path::new("NOTES.md")).is_ok(),
            "the committed tree must contain the staged path"
        );
        assert!(
            tree.get_path(Path::new("DRAFT.md")).is_err(),
            "an unrelated staged file must not be swept into the commit"
        );
        assert!(
            repo.index()
                .unwrap()
                .get_path(Path::new("DRAFT.md"), 0)
                .is_some(),
            "the unrelated file must still be staged after the commit"
        );
    }

    /// `commit_single_file_change` with `Some(AuthorOverride)` must
    /// attribute the new commit to the override identity, not the
    /// ambient `user.name`/`user.email` the fixture repo configures.
    ///
    /// The level-0 test above only ever passed `None`; a dropped
    /// override would silently mis-attribute every state-change and
    /// priority-change commit in production (both callers thread an
    /// `author` parameter through for exactly this purpose). This test
    /// also checks the committed BLOB's bytes, not just that the path
    /// is present in the tree — the level-0 test asserted presence
    /// only, which would not catch a staged-empty-file bug.
    #[test]
    fn commit_single_file_change_honors_author_override() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let workdir = repo.workdir().unwrap().to_path_buf();
        drop(repo);

        let file_path = workdir.join("NOTES.md");
        fs::write(&file_path, "some notes\n").unwrap();

        let author = AuthorOverride {
            name: "Override Author".to_owned(),
            email: "override@invalid.local".to_owned(),
        };

        commit_single_file_change(
            &workdir,
            "test-topic",
            &file_path,
            CommitType::Chore,
            "add notes",
            Some(&author),
        )
        .expect("commit_single_file_change should succeed with an author override");

        let repo = Repository::open(&workdir).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(
            head.author().name(),
            Some("Override Author"),
            "commit author name must come from the override, not ambient git config"
        );
        assert_eq!(
            head.author().email(),
            Some("override@invalid.local"),
            "commit author email must come from the override, not ambient git config"
        );

        let tree = head.tree().unwrap();
        let entry = tree
            .get_path(Path::new("NOTES.md"))
            .expect("committed tree must contain the staged path");
        let object = entry.to_object(&repo).unwrap();
        let blob = object
            .as_blob()
            .expect("NOTES.md entry must peel to a blob");
        assert_eq!(
            blob.content(),
            b"some notes\n",
            "committed blob bytes must match the staged file content, not just its path"
        );
    }

    // -----------------------------------------------------------------------
    // read_pi_snapshot: missing-ref promotion to GitOpsError::RefNotFound
    // -----------------------------------------------------------------------
    //
    // `diff_and_snapshot_errors` leaf, Step 3: a missing snapshot ref must
    // be distinguishable from any other libgit2 failure so `diff.rs` can
    // map it to `UmbodError::NotFound` (E_NOTFOUND/4) instead of falling
    // through to E_INTERNAL/15.

    /// A ref that was never written must surface as `RefNotFound`, not
    /// the catch-all `Git` variant.
    #[test]
    fn read_pi_snapshot_missing_ref_is_ref_not_found() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());

        let err = super::read_pi_snapshot(&repo, "never-written", 1).unwrap_err();
        assert!(
            matches!(err, super::GitOpsError::RefNotFound { .. }),
            "expected GitOpsError::RefNotFound, got: {err:?}"
        );
    }

    /// The `ref_name` carried by `RefNotFound` must be the actual
    /// snapshot ref that failed to resolve, not a placeholder — callers
    /// (e.g. `diff.rs`) surface it directly in their `NotFound` message.
    #[test]
    fn read_pi_snapshot_missing_ref_carries_ref_name() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());

        let err = super::read_pi_snapshot(&repo, "ghost-topic", 7).unwrap_err();
        match err {
            super::GitOpsError::RefNotFound { ref_name } => {
                assert_eq!(ref_name, super::snapshot_ref_name("ghost-topic", 7));
            }
            other => panic!("expected GitOpsError::RefNotFound, got: {other:?}"),
        }
    }

    /// A snapshot ref that DOES exist must still read back normally —
    /// the `NotFound` promotion must not shadow the success path.
    #[test]
    fn read_pi_snapshot_existing_ref_still_succeeds() {
        let dir = tempdir().unwrap();
        let repo = init_bare_repo(dir.path());
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let files: Vec<(&Path, Vec<u8>)> = vec![(Path::new("INTENT.md"), b"hello".to_vec())];
        super::write_pi_snapshot(&repo, "alpha", 1, &files, &sig).unwrap();

        let read_back = super::read_pi_snapshot(&repo, "alpha", 1).unwrap();
        assert_eq!(read_back.len(), 1);
        assert_eq!(read_back[0].0, PathBuf::from("INTENT.md"));
        assert_eq!(read_back[0].1, b"hello");
    }
}
