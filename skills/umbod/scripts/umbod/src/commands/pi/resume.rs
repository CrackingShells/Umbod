//! `umbod resume <topic>` — exit `paused` or `stalled` back to `active`.
//!
//! Wraps the [`crate::state::Trigger::UmbodResume`] FSM edge. Both
//! `Paused → Active` and `Stalled → Active` are encoded in
//! [`crate::state::can_transition`] under the same trigger, so this
//! handler does not need to inspect the source state.

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_working_branch;
use crate::identity::AuthorOverride;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `umbod resume <topic>` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_resume_as`] with
/// `author = None` so existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_resume_as`].
#[allow(dead_code)]
pub fn run_resume(topic: &str, worktree_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_resume_as(topic, worktree_root, None, mode, color)
}

/// Run the `umbod resume <topic>` command with an optional author
/// override.
///
/// `worktree_root` is the path to the per-topic worktree. `author`
/// overrides the resolved PI identity on the state-change commit;
/// `None` falls back to `user.*` (or the synthetic `umbod` fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition, or any libgit2 / I/O failure surfaces during
/// STATUS write or commit.
pub fn run_resume_as(
    topic: &str,
    worktree_root: &Path,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_working_branch(&repo)?;
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::UmbodResume, author)?;
    print_state_change_summary("resume", topic, from, to, mode, color);
    Ok(())
}
