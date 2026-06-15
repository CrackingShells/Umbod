//! `wkas resume <topic>` — exit `paused` or `stalled` back to `active`.
//!
//! Wraps the [`crate::state::Trigger::WkasResume`] FSM edge. Both
//! `Paused → Active` and `Stalled → Active` are encoded in
//! [`crate::state::can_transition`] under the same trigger, so this
//! handler does not need to inspect the source state.

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_main;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `wkas resume <topic>` command inside the topic's worktree.
///
/// `worktree_root` is the path to the per-topic worktree. On success a
/// one-line summary is printed (human or JSON depending on `mode`).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition (e.g. resuming an `active` topic), or any
/// libgit2 / I/O failure surfaces during STATUS write or commit.
pub fn run_resume(topic: &str, worktree_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_main(&repo)?;
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::WkasResume)?;
    print_state_change_summary("resume", topic, from, to, mode, color);
    Ok(())
}
