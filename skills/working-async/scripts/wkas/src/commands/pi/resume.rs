//! `wkas resume <topic>` — exit `paused` or `stalled` back to `active`.
//!
//! Wraps the [`crate::state::Trigger::WkasResume`] FSM edge. Both
//! `Paused → Active` and `Stalled → Active` are encoded in
//! [`crate::state::can_transition`] under the same trigger, so this
//! handler does not need to inspect the source state.

use std::path::Path;

use anyhow::Result;

use crate::commands::pi::state_change::apply_state_change;
use crate::state::Trigger;

/// Run the `wkas resume <topic>` command inside the topic's worktree.
///
/// `worktree_root` is the path to the per-topic worktree.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition (e.g. resuming an `active` topic), or any
/// libgit2 / I/O failure surfaces during STATUS write or commit.
pub fn run_resume(topic: &str, worktree_root: &Path) -> Result<()> {
    apply_state_change(worktree_root, topic, Trigger::WkasResume).map(|_| ())
}
