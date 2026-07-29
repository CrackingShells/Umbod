//! Git operations: branch creation, checkout, snapshot refs, cycle tags, pre-commit hook.
//!
//! This module is the protocol-specific git layer for `umbod`. `umbod
//! begin-cycle` checks out `topic/<slug>` itself (see
//! [`checkout_topic_branch`]) before the cycle-boundary sync runs, so
//! this module implements the three protocol operations the design plan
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
//! Branch creation (the `topic/<slug>` branch off `main`) uses `git2`
//! directly via [`create_topic_branch`].

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use git2::{ObjectType, Oid, Repository};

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
}

/// Result alias for git_ops APIs.
pub type GitOpsResult<T> = std::result::Result<T, GitOpsError>;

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
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    if !statuses.is_empty() {
        return Err(GitOpsError::Invalid(
            "working tree has uncommitted tracked changes; commit or stash before \
             creating a topic branch"
                .to_owned(),
        ));
    }

    // Resolve HEAD to a commit and create the branch from it.
    let head = repo.head()?.peel_to_commit()?;
    repo.branch(&branch_name, &head, false)?;
    Ok(())
}

/// Expected refusal shape from [`checkout_branch`]'s inner `Result`.
///
/// Both variants are conditions the primitive detects itself before
/// touching the working tree or `HEAD`; the caller owns the recovery
/// hint in its user-facing wording (e.g. `checkout_topic_branch` points
/// at `umbod begin-cycle`/`umbod init`, a future caller might point
/// elsewhere), so the enum carries no message of its own.
// EXHAUSTIVE: these are the only two conditions the primitive itself
// gates on before checkout. A new variant means a new pre-checkout
// invariant the primitive is asked to enforce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutBlock {
    /// The working tree has uncommitted tracked changes (untracked and
    /// ignored files excluded — see the dirty-tree gate below).
    DirtyTree,
    /// `branch_name` does not exist as a local branch.
    BranchMissing,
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
/// see (e.g. an unclean index from a prior interrupted merge) surfaces as
/// an error rather than being silently clobbered.
///
/// The nested `Result` mirrors [`MergeNoFfResult`]: an expected block
/// ([`CheckoutBlock::DirtyTree`] or [`CheckoutBlock::BranchMissing`]) is
/// data the caller words for itself, while a genuine libgit2 failure
/// stays in the outer `Err`.
///
/// # Errors
///
/// - Outer [`anyhow::Error`] for any libgit2 failure (HEAD unresolvable,
///   status read failure, peel or checkout failure, `set_head` failure).
/// - Inner [`Err(CheckoutBlock::DirtyTree)`] when the working tree has
///   uncommitted tracked changes.
/// - Inner [`Err(CheckoutBlock::BranchMissing)`] when `branch_name` does
///   not exist as a local branch.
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

    // Gate on dirty tracked tree — same options as `create_topic_branch`.
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = repo
        .statuses(Some(&mut opts))
        .with_context(|| "checkout_branch: could not read repository status")?;
    if !statuses.is_empty() {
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

    // Safe checkout (not force): preserves untracked files and surfaces
    // any residual conflicts rather than clobbering them.
    let mut co = git2::build::CheckoutBuilder::new();
    co.safe();
    repo.checkout_tree(&target_obj, Some(&mut co))
        .with_context(|| format!("checkout of `{branch_name}` failed"))?;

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
/// [`CheckoutBlock`] onto the two refusal strings below (unchanged from
/// before this function was split out).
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
///   changes (recovery: commit or stash, then re-run).
/// - [`UmbodError::Refused`] when the `topic/<slug>` branch does not exist
///   (recovery: run `umbod init <slug>` first).
/// - [`anyhow::Error`] for any libgit2 failure (HEAD unresolvable,
///   checkout failure).
pub fn checkout_topic_branch(repo: &Repository, slug: &str) -> Result<()> {
    let branch_name = format!("topic/{slug}");

    match checkout_branch(repo, &branch_name)? {
        Ok(()) => Ok(()),
        Err(CheckoutBlock::DirtyTree) => Err(UmbodError::Refused(format!(
            "working tree has uncommitted tracked changes; commit or stash, \
             then re-run `umbod begin-cycle {slug}`"
        ))
        .into()),
        Err(CheckoutBlock::BranchMissing) => Err(UmbodError::Refused(format!(
            "branch `{branch_name}` does not exist; run `umbod init {slug}` first"
        ))
        .into()),
    }
}

/// Refuse if HEAD of `repo` is not on the configured working branch.
///
/// PI mutating subcommands (`ack`, `inbox`, `pause`, `resume`,
/// `reopen`, `close`, `priority`, `repair`) edit the four
/// protocol-canonical PI files under `__threads__/<slug>/`, which
/// live on the working branch post-amendment-A1. Running any of them
/// while HEAD points elsewhere (typically a `topic/<slug>` checkout
/// left by `umbod begin-cycle`) would land the mutation on the wrong
/// branch silently.
///
/// The check reads HEAD's shorthand and compares it against the
/// configured working branch (resolved via [`working_branch`],
/// defaulting to `main`). Detached HEAD surfaces as `<detached>` in
/// the diagnostic, with the same recovery hint —
/// `git checkout <branch>` from the project root realigns either
/// case. Mirrors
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
///   diagnostic names both the expected branch and the actual HEAD so
///   the PI can choose between `git checkout <branch>` and
///   re-invocation from the project root.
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
        "umbod subcommand must run on `{expected}` (current: `{actual}`). \
         Run `git checkout {expected}` from the project root and retry."
    ))
    .into())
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
/// - [`GitOpsError::Git`] when the ref does not exist or any tree/blob
///   read fails.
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
    let r = repo.find_reference(&ref_name)?;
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
/// - [`GitOpsError::Git`] for any libgit2 failure resolving the snapshot
///   refs.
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
///    advances `refs/heads/<into_branch>` and `HEAD` to the `from`
///    commit, then checks out the new tree into the working directory.
/// 4. Otherwise computes the in-memory merge of the two trees against
///    their merge base. Conflicts → [`Err(MergeConflict { paths })`]
///    with no ref/working-tree mutation. Clean merge → writes the merge
///    tree, creates a 2-parent commit on `into_branch`, advances the
///    ref + `HEAD`, and checks out the merge tree.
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

    // Fast-forward path: `into` is a strict ancestor of `from` AND the
    // caller opted in. Otherwise we materialise a merge commit.
    let into_is_ancestor =
        repo.graph_descendant_of(from_commit.id(), into_commit.id())?;
    if options.ff_when_possible && into_is_ancestor {
        // Advance the into ref to `from`, then refresh HEAD + worktree.
        let mut into_ref = repo.find_reference(&into_ref_name)?;
        into_ref.set_target(
            from_commit.id(),
            &format!("umbod: fast-forward {into_branch} to {from_ref}"),
        )?;
        // Only update HEAD if we're currently on the into branch (the
        // typical case for begin-cycle / finish-cycle). When HEAD is
        // elsewhere the caller is responsible for re-aligning.
        let head_on_into = repo
            .head()
            .ok()
            .and_then(|h| h.shorthand().map(str::to_owned))
            .as_deref()
            == Some(into_branch);
        if head_on_into {
            // `force()` rather than `safe()`: callers (begin-cycle /
            // finish-cycle) gate the working tree before invoking us
            // (checkout_topic_branch + L3 gate), so any
            // unstaged-but-tracked content has already been refused.
            // Untracked files are preserved by libgit2 regardless of
            // strategy. `safe()` skips files that differ in the worktree
            // from the prior HEAD, which silently drops the new tree
            // entries we just promoted to.
            let mut co = git2::build::CheckoutBuilder::new();
            co.force();
            repo.checkout_head(Some(&mut co))
                .with_context(|| "checkout after fast-forward failed")?;
        }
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

    let mut into_ref = repo.find_reference(&into_ref_name)?;
    into_ref.set_target(
        commit_oid,
        &format!("umbod: merge {from_ref} into {into_branch}"),
    )?;

    let head_on_into = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_owned))
        .as_deref()
        == Some(into_branch);
    if head_on_into {
        // See rationale on the fast-forward branch: callers gate the
        // working tree before we run, so `force()` is the right strategy
        // for surfacing the new merged tree into the worktree.
        let mut co = git2::build::CheckoutBuilder::new();
        co.force();
        repo.checkout_head(Some(&mut co))
            .with_context(|| "checkout after merge commit failed")?;
    }

    Ok(Ok(MergeOutcome::MergeCommitMade { oid: commit_oid }))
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
    use std::path::Path;

    use git2::Repository;
    use tempfile::tempdir;

    use super::working_branch;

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
}
