//! Git operations: branch creation, worktrees, snapshot refs, cycle tags.
//!
//! This module is the protocol-specific git layer for `wkas`. It implements
//! the four operations the design plan (R01 §"Git discipline") requires the
//! CLI to perform:
//!
//! 1. **Worktree-per-active-topic** — each `topic/<slug>` branch is checked
//!    out into `<project_root>/.wkas/worktrees/<slug>/` so the PI's main
//!    working tree is never thrashed by `git checkout` between topics.
//! 2. **Hidden snapshot refs** — `refs/wkas/snapshots/<slug>/<NNN>` capture
//!    the four PI files (INTENT/INBOX/QUESTIONS/STATUS) at every
//!    `begin-cycle`. They live under `refs/wkas/`, not `refs/heads/`, so
//!    they never appear in `git log`. `wkas diff` is a `git diff` between
//!    two such refs.
//! 3. **Cycle tags** — lightweight tag `cycle/<slug>/<NNN>` at the cycle's
//!    final commit. Replay-from-git is a load-bearing invariant:
//!    `git checkout cycle/<slug>/<NNN>` reproduces the cycle exactly.
//! 4. **Pre-commit hook** — installed by `wkas init` to run `wkas validate`
//!    on every commit. Idempotent via a `# wkas-managed` sentinel line so
//!    re-running `wkas init` on an existing project does not duplicate the
//!    hook nor stomp a hook the user wrote by hand.
//!
//! `git2` cannot drive `git worktree add/remove/list` directly (the
//! libgit2 C API has no public worktree-add entry point in the version
//! pinned here), so worktree subcommands shell out to the `git` CLI via
//! [`std::process::Command`]. Branch creation uses `git2` directly.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{ObjectType, Oid, Repository};

use crate::state::{SnapshotLoader, PI_FILES};

// ===========================================================================
// Step 1: Worktree create/remove + branch ops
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

/// Compute the worktree path for `slug` under `project_root`.
///
/// Pure path arithmetic; does not touch the filesystem.
#[must_use]
pub fn worktree_path(project_root: &Path, slug: &str) -> PathBuf {
    project_root.join(".wkas").join("worktrees").join(slug)
}

/// Create the `topic/<slug>` branch off the current `HEAD` of `repo`.
///
/// Refuses if:
/// - the branch already exists (would silently re-point on overwrite),
/// - the working tree has unstaged or staged changes (would carry PI work
///   into the topic branch unintentionally — fail loud).
///
/// Does NOT check out the branch — `create_worktree` is the next step
/// and uses `git worktree add` to populate the worktree directory.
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
    // and unstaged changes; we exclude untracked since `wkas init` may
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

/// Create a per-topic worktree at `<project_root>/.wkas/worktrees/<slug>/`
/// checked out to `topic/<slug>`.
///
/// Shells out to `git worktree add` because libgit2 0.18 does not expose
/// the worktree-add C API in a stable way. The branch must already exist
/// (call [`create_topic_branch`] first).
///
/// # Errors
///
/// - [`GitOpsError::Invalid`] when the worktree directory already
///   exists (would conflict with the `git worktree add` invocation).
/// - [`GitOpsError::Subprocess`] when `git worktree add` exits non-zero.
/// - [`GitOpsError::Io`] for filesystem failures while preparing the
///   parent `.wkas/worktrees/` directory.
pub fn create_worktree(repo: &Repository, slug: &str) -> GitOpsResult<PathBuf> {
    let project_root = repo
        .workdir()
        .ok_or_else(|| GitOpsError::Invalid("repository is bare; cannot host a worktree".to_owned()))?;
    let target = worktree_path(project_root, slug);

    if target.exists() {
        return Err(GitOpsError::Invalid(format!(
            "worktree path `{}` already exists",
            target.display()
        )));
    }

    // Ensure the parent .wkas/worktrees/ directory exists before git
    // tries to populate it.
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }

    let branch = format!("topic/{slug}");
    // BORROW: target.to_str() returns Option<&str>; on non-UTF-8 paths we
    // fall back to a placeholder — Command accepts &str via &OsStr coercion.
    run_git(
        project_root,
        &[
            "worktree",
            "add",
            target.to_str().unwrap_or("<non-utf8 path>"),
            &branch,
        ],
    )?;
    Ok(target)
}

/// Remove the per-topic worktree for `slug`.
///
/// Idempotent in spirit: if the worktree directory does not exist we
/// return `Ok(())` rather than erroring, because closing a topic that
/// was never opened in a worktree (cycle ran in main checkout) should
/// not fail.
///
/// # Errors
///
/// - [`GitOpsError::Subprocess`] when `git worktree remove` exits
///   non-zero for reasons other than "not found".
/// - [`GitOpsError::Invalid`] when the repo is bare.
pub fn remove_worktree(repo: &Repository, slug: &str) -> GitOpsResult<()> {
    let project_root = repo
        .workdir()
        .ok_or_else(|| GitOpsError::Invalid("repository is bare; cannot host a worktree".to_owned()))?;
    let target = worktree_path(project_root, slug);
    if !target.exists() {
        return Ok(());
    }
    run_git(
        project_root,
        &[
            "worktree",
            "remove",
            target.to_str().unwrap_or("<non-utf8 path>"),
        ],
    )?;
    Ok(())
}

/// Add `.wkas/worktrees/` to `<project_root>/.gitignore` if not already
/// present. Idempotent — running twice is a no-op.
///
/// The worktree directory holds git's per-worktree metadata (a
/// `.git` file pointing at the main repo's `worktrees/` registry) and
/// must never be committed to project history.
///
/// # Errors
///
/// - [`GitOpsError::Io`] for any read/write failure on `.gitignore`.
pub fn ensure_gitignore_entry(project_root: &Path) -> GitOpsResult<()> {
    let path = project_root.join(".gitignore");
    let line = ".wkas/worktrees/";
    let existing = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    if existing.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    let mut buf = existing;
    if !buf.is_empty() && !buf.ends_with('\n') {
        buf.push('\n');
    }
    buf.push_str(line);
    buf.push('\n');
    fs::write(&path, buf)?;
    Ok(())
}

/// Run `git <args>` in `cwd`, capturing stdout+stderr and converting a
/// non-zero exit into [`GitOpsError::Subprocess`].
fn run_git(cwd: &Path, args: &[&str]) -> GitOpsResult<std::process::Output> {
    let output = Command::new("git").args(args).current_dir(cwd).output()?;
    if !output.status.success() {
        // BORROW: from_utf8_lossy returns Cow<str>; `to_owned()` materialises
        // a `String` for the error variant.
        let stderr_str = String::from_utf8_lossy(&output.stderr);
        return Err(GitOpsError::Subprocess {
            argv: format!("git {}", args.join(" ")),
            status: output.status.to_string(),
            stderr: stderr_str.trim().to_owned(),
        });
    }
    Ok(output)
}

// ===========================================================================
// Step 2: Snapshot refs for `wkas diff`
// ===========================================================================

/// Reference name for the snapshot of `slug`'s PI files at cycle `cycle`.
///
/// Format: `refs/wkas/snapshots/<slug>/<NNN>` with three-digit zero-pad.
/// Lives under `refs/wkas/` (not `refs/heads/`) so `git log`, `git
/// branch`, and `git tag` ignore it — the snapshot history is invisible
/// to the PI's normal git workflow.
#[must_use]
pub fn snapshot_ref_name(slug: &str, cycle: u32) -> String {
    format!("refs/wkas/snapshots/{slug}/{cycle:03}")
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
/// the tree under a ref), and force-updates `refs/wkas/snapshots/<slug>/<NNN>`
/// to that commit.
///
/// Uses parent-less commits rather than raw tree refs because git tooling
/// (notably `git diff <ref> <ref>`) operates on commit-ish refs more
/// reliably; the cost is one extra small commit object per snapshot.
///
/// # Errors
///
/// - [`GitOpsError::Git`] for any libgit2 failure (blob/tree/commit
///   creation, ref update, signature lookup).
/// - [`GitOpsError::Invalid`] when a path argument is not a UTF-8 basename.
pub fn write_pi_snapshot(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    files: &[(&Path, Vec<u8>)],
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

    // Synthesize a fixed signature so snapshot commits do not depend on
    // user.name/user.email config (tests run in temp repos where those
    // may be unset).
    let sig = git2::Signature::now("wkas", "wkas@invalid.local")?;
    let message = format!("wkas snapshot: topic={slug} cycle={cycle:03}");
    let commit_oid = repo.commit(None, &sig, &sig, &message, &tree, &[])?;

    let ref_name = snapshot_ref_name(slug, cycle);
    repo.reference(&ref_name, commit_oid, true, "wkas: write_pi_snapshot")?;
    Ok(commit_oid)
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
/// This is the default `wkas diff` mode (no `--to`).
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
/// Wraps a `&Repository` so callers can construct it cheaply per
/// `wkas wake` and feed it to `state::auto_flip` / `state::classify_signal`.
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
    /// Load the `(topic, cycle)` snapshot from `refs/wkas/snapshots/<topic>/<NNN>`.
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
// Step 4: Pre-commit hook installer
// ===========================================================================

/// Sentinel comment line that marks a hook as wkas-managed.
///
/// Re-runs of [`install_precommit_hook`] detect this exact line in the
/// existing hook file and skip rewriting; absence of the line means the
/// PI authored the hook by hand and we must not stomp it.
pub const HOOK_SENTINEL: &str = "# wkas-managed";

/// Hook script body installed at `.git/hooks/pre-commit`.
///
/// `set -e` so any failure aborts the commit. `exec` replaces the shell
/// with `wkas validate` so its exit status is the hook's exit status
/// (no shell wrapping noise in `git commit` output).
const HOOK_BODY: &str = "#!/usr/bin/env bash
# wkas-managed
set -e
exec wkas validate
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
    /// Hook existed with the `# wkas-managed` sentinel; we left it alone.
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
/// | present, contains `# wkas-managed` | * | [`HookInstallResult::Already`] (no write) |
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
