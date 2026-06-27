//! `umbod pause <topic>` — flip a topic's STATUS state to `paused`.
//!
//! Wraps the [`crate::state::Trigger::UmbodPause`] FSM edge. The legal
//! source states are `Active`, `NeedsPiReview`, and `Blocked`; any
//! other source state surfaces as an FSM-illegal error from
//! [`crate::state::can_transition`].

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_working_branch;
use crate::identity::AuthorOverride;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `umbod pause <topic>` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_pause_as`] with
/// `author = None` so existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_pause_as`].
#[allow(dead_code)]
pub fn run_pause(topic: &str, worktree_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_pause_as(topic, worktree_root, None, mode, color)
}

/// Run the `umbod pause <topic>` command with an optional author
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
pub fn run_pause_as(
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
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::UmbodPause, author)?;
    print_state_change_summary("pause", topic, from, to, mode, color);
    Ok(())
}
