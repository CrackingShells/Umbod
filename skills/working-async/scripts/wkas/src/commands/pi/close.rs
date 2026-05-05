//! `wkas close <topic>` — flip any non-closed topic to `closed`.
//!
//! Wraps the [`crate::state::Trigger::WkasClose`] FSM edge. The legal
//! source states are `Active`, `NeedsPiReview`, `Blocked`, `Paused`,
//! and `Stalled`; closing an already-`Closed` topic is rejected by the
//! FSM.
//!
//! ## Confirm-on-recent-activity prompt
//!
//! The leaf design suggests "prompt for confirmation if the topic was
//! active in the last cycle". The CLI surface locked in by the
//! `cargo_scaffold` leaf does NOT expose a `--confirm` flag on
//! `wkas close`, and the design also requires `wkas` to be
//! non-interactive. We therefore *deliberately* do not prompt: this
//! handler always proceeds. A future leaf may add a `--confirm` flag
//! and gate the prompt-equivalent on it.

use std::path::Path;

use anyhow::Result;

use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::state::Trigger;

/// Run the `wkas close <topic>` command inside the topic's worktree.
///
/// On success a one-line summary is printed (human or JSON form).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition (already `closed`), or any libgit2 / I/O
/// failure surfaces during STATUS write or commit.
pub fn run_close(topic: &str, worktree_root: &Path, json: bool) -> Result<()> {
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::WkasClose)?;
    print_state_change_summary("close", topic, from, to, json);
    Ok(())
}
