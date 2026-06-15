//! `wkas pause <topic>` — flip a topic's STATUS state to `paused`.
//!
//! Wraps the [`crate::state::Trigger::WkasPause`] FSM edge. The legal
//! source states are `Active`, `NeedsPiReview`, and `Blocked`; any
//! other source state surfaces as an FSM-illegal error from
//! [`crate::state::can_transition`].

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_main;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `wkas pause <topic>` command inside the topic's worktree.
///
/// `worktree_root` is the path to the per-topic worktree
/// (`<project>/.wkas/worktrees/<topic>/`) — that is where the
/// `topic/<topic>` branch is checked out and where the state-change
/// commit lands. On success a one-line summary is printed (human form
/// or JSON envelope depending on `mode`).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition, or any libgit2 / I/O failure surfaces during
/// STATUS write or commit. See
/// [`crate::commands::pi::state_change::apply_state_change`] for the
/// full error taxonomy.
pub fn run_pause(topic: &str, worktree_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_main(&repo)?;
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::WkasPause)?;
    print_state_change_summary("pause", topic, from, to, mode, color);
    Ok(())
}
