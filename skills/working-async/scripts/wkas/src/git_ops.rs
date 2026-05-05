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
//!    the four PI files at every `begin-cycle` (added in a later step).
//! 3. **Cycle tags** — lightweight tag `cycle/<slug>/<NNN>` (later step).
//! 4. **Pre-commit hook** — installed by `wkas init` (later step).
//!
//! `git2` cannot drive `git worktree add/remove/list` directly (the
//! libgit2 C API has no public worktree-add entry point in the version
//! pinned here), so worktree subcommands shell out to the `git` CLI via
//! [`std::process::Command`]. Branch creation uses `git2` directly.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::Repository;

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
