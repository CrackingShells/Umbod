//! Subprocess wiring for the `managing-roadmaps` skill.
//!
//! This module owns the `dirtree-rdm.sh` adapter used by
//! `commands::llm::finish_cycle::run_finish_cycle` to advance a leaf
//! node's status when a topic has a corresponding `__roadmap__/<slug>/`.
//! The cross-skill contract is intentionally narrow: `umbod` shells out
//! via `bash <script> update <node_path> <status>` and never touches
//! the roadmap files itself. That keeps the leaf spec's "no duplicate
//! logic from `dirtree-rdm`" gate satisfied — the skill is the single
//! source of truth for `__roadmap__/` mutations.
//!
//! The script lives at `$HOME/.claude/skills/managing-roadmaps/scripts/
//! dirtree-rdm.sh` in this dev environment. Tests run on hosts that
//! lack this file (CI, fresh clones) skip gracefully via
//! [`script_path`] returning a non-existent path that callers detect
//! with [`std::path::Path::is_file`].

use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

/// Errors returned by [`update_roadmap_node`].
///
/// Internal taxonomy for the `dirtree-rdm.sh` adapter; not surfaced
/// across the public crate boundary, so we mark it
/// `#[allow(clippy::exhaustive_enums)]` and rely on exhaustive matching
/// at the one call site (`finish_cycle::run_finish_cycle`).
#[allow(clippy::exhaustive_enums)]
// EXHAUSTIVE: only the `finish_cycle` call site matches on this enum
// today; any new variant must be wired there explicitly so a stray
// addition is a compile-time review point rather than a silent skip.
#[derive(Debug, Error)]
pub enum RoadmapError {
    /// `$HOME` is unset (rare; only on `umbod`-from-cron-style hosts).
    #[error("HOME environment variable is not set; cannot locate dirtree-rdm.sh")]
    HomeUnset,
    /// `dirtree-rdm.sh` is not present at the expected path.
    #[error("dirtree-rdm.sh not found at `{path}`; the managing-roadmaps skill is not installed")]
    ScriptMissing {
        /// Absolute path we probed.
        path: PathBuf,
    },
    /// Spawning `bash <script>` failed at the OS level.
    #[error("failed to spawn `bash {script}`: {source}")]
    Spawn {
        /// Path passed to `bash` as the script argument.
        script: PathBuf,
        /// Underlying I/O error from [`std::process::Command::output`].
        #[source]
        source: std::io::Error,
    },
    /// `dirtree-rdm.sh` exited with a non-zero status.
    #[error("dirtree-rdm.sh update {node_path} {status} exited {exit}: {stderr}")]
    NonZeroExit {
        /// Node path argument we forwarded to the script.
        node_path: String,
        /// Status argument we forwarded to the script.
        status: String,
        /// Exit-code rendering (matches `std::process::ExitStatus::Display`).
        exit: String,
        /// Captured stderr from the child, trimmed.
        stderr: String,
    },
}

/// Shorthand for `Result<T, RoadmapError>`.
type RoadmapResult<T> = Result<T, RoadmapError>;

/// Compute the absolute path to `dirtree-rdm.sh` under `$HOME`.
///
/// Returns [`RoadmapError::HomeUnset`] when `HOME` is unset; otherwise
/// returns `<HOME>/.claude/skills/managing-roadmaps/scripts/dirtree-rdm.sh`
/// regardless of whether the file actually exists. Existence is checked
/// at the call site so callers can distinguish "not installed" from
/// other failure modes.
///
/// # Errors
///
/// Returns [`RoadmapError::HomeUnset`] when `std::env::var("HOME")` is
/// `Err`.
fn script_path() -> RoadmapResult<PathBuf> {
    let home = std::env::var("HOME").map_err(|_| RoadmapError::HomeUnset)?;
    let p = PathBuf::from(home)
        .join(".claude")
        .join("skills")
        .join("managing-roadmaps")
        .join("scripts")
        .join("dirtree-rdm.sh");
    Ok(p)
}

/// Returns `true` iff `<project_root>/__roadmap__/<slug>/README.md` exists.
///
/// Used by `commands::llm::finish_cycle::run_finish_cycle` to gate the
/// roadmap-update step: a topic without a roadmap directory does not
/// trigger any subprocess invocation, regardless of whether the caller
/// passed `--roadmap-refs`.
///
/// The check is on the `README.md` file (not just the directory) so a
/// half-initialised roadmap directory — say, an empty `__roadmap__/<slug>/`
/// left over from a `mkdir` — is treated as absent. `dirtree-rdm init`
/// creates the README atomically; that file is the canonical signal
/// that the directory is a real roadmap.
#[must_use]
pub fn topic_has_roadmap(slug: &str, project_root: &Path) -> bool {
    project_root
        .join("__roadmap__")
        .join(slug)
        .join("README.md")
        .is_file()
}

/// Shell out to `bash <dirtree-rdm.sh> update <node_path> <status>`.
///
/// `slug` is unused in the script invocation itself but accepted for
/// symmetry with [`topic_has_roadmap`] and to give the call site one
/// uniform shape. `node_path` is the leaf or directory path inside
/// `__roadmap__/<slug>/`; `status` is one of the script's accepted
/// values (`planned`, `inprogress`, `done`, `amendment`, `blocked`).
///
/// The child process is invoked with `current_dir = project_root` so
/// that any relative-path arithmetic the script performs resolves
/// against the project's working tree, not `umbod`'s.
///
/// # Errors
///
/// Returns:
/// - [`RoadmapError::HomeUnset`] when `$HOME` is unset.
/// - [`RoadmapError::ScriptMissing`] when `dirtree-rdm.sh` is absent.
/// - [`RoadmapError::Spawn`] on OS-level spawn failure.
/// - [`RoadmapError::NonZeroExit`] on a non-zero exit code from the
///   script (typically: invalid status, missing node, malformed README).
pub fn update_roadmap_node(
    slug: &str,
    node_path: &str,
    status: &str,
    project_root: &Path,
) -> RoadmapResult<()> {
    let _ = slug;
    let script = script_path()?;
    if !script.is_file() {
        return Err(RoadmapError::ScriptMissing { path: script });
    }
    let output = Command::new("bash")
        .arg(&script)
        .arg("update")
        .arg(node_path)
        .arg(status)
        .current_dir(project_root)
        .output()
        .map_err(|source| RoadmapError::Spawn {
            script: script.clone(),
            source,
        })?;
    if output.status.success() {
        return Ok(());
    }
    // BORROW: from_utf8_lossy returns Cow<str>; `to_owned()` materialises
    // an owned String for the error variant since stderr bytes outlive
    // this call only as &[u8] borrowed from `output`.
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    Err(RoadmapError::NonZeroExit {
        node_path: node_path.to_owned(),
        status: status.to_owned(),
        exit: output.status.to_string(),
        stderr: stderr_str.trim().to_owned(),
    })
}
