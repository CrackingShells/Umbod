//! `wkas pause <topic>` — flip a topic's STATUS state to `paused`.
//!
//! Wraps the [`crate::state::Trigger::WkasPause`] FSM edge. The legal
//! source states are `Active`, `NeedsPiReview`, and `Blocked`; any
//! other source state surfaces as an FSM-illegal error from
//! [`crate::state::can_transition`].

use std::path::Path;

use anyhow::Result;

use crate::commands::pi::state_change::apply_state_change;
use crate::state::Trigger;

/// Run the `wkas pause <topic>` command inside the topic's worktree.
///
/// `worktree_root` is the path to the per-topic worktree
/// (`<project>/.wkas/worktrees/<topic>/`) — that is where the
/// `topic/<topic>` branch is checked out and where the state-change
/// commit lands.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition, or any libgit2 / I/O failure surfaces during
/// STATUS write or commit. See
/// [`crate::commands::pi::state_change::apply_state_change`] for the
/// full error taxonomy.
pub fn run_pause(topic: &str, worktree_root: &Path) -> Result<()> {
    apply_state_change(worktree_root, topic, Trigger::WkasPause).map(|_| ())
}
