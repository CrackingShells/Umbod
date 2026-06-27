//! `umbod close <topic>` — flip any non-closed topic to `closed`.
//!
//! Wraps the [`crate::state::Trigger::UmbodClose`] FSM edge. The legal
//! source states are `Active`, `NeedsPiReview`, `Blocked`, `Paused`,
//! and `Stalled`; closing an already-`Closed` topic is rejected by the
//! FSM.
//!
//! ## `--no-ff` merge into `main`
//!
//! Earlier design sketches paired this handler with a `--no-ff` merge
//! of `topic/<slug>` back into `main` at topic shutdown. That merge
//! never landed: post-amendment-A1 the PI is already on `main` when
//! invoking `umbod close` (see [`assert_head_on_working_branch`]) and there is no
//! per-topic branch to fold in here — the cycle-boundary merge pair
//! (`begin-cycle` pulls main, `finish-cycle` merges back) handles all
//! topic↔main propagation. The shared
//! [`crate::git_ops::merge_no_ff`] helper exists as the single
//! implementation of that discipline for the two cycle handlers and is
//! ready to be wired here if a future leaf reintroduces a close-time
//! merge.
//!
//! ## Confirm-on-recent-activity prompt
//!
//! The leaf design suggests "prompt for confirmation if the topic was
//! active in the last cycle". The CLI surface locked in by the
//! `cargo_scaffold` leaf does NOT expose a `--confirm` flag on
//! `umbod close`, and the design also requires `umbod` to be
//! non-interactive. We therefore *deliberately* do not prompt: this
//! handler always proceeds. A future leaf may add a `--confirm` flag
//! and gate the prompt-equivalent on it.

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_working_branch;
use crate::identity::AuthorOverride;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `umbod close <topic>` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_close_as`] with
/// `author = None` so existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_close_as`].
#[allow(dead_code)]
pub fn run_close(topic: &str, worktree_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_close_as(topic, worktree_root, None, mode, color)
}

/// Run the `umbod close <topic>` command with an optional author
/// override.
///
/// `author` overrides the resolved PI identity on the state-change
/// commit; `None` falls back to `user.*` (or the synthetic `umbod`
/// fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when STATUS is missing/malformed, the FSM
/// rejects the transition (already `closed`), or any libgit2 / I/O
/// failure surfaces during STATUS write or commit.
pub fn run_close_as(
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
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::UmbodClose, author)?;
    print_state_change_summary("close", topic, from, to, mode, color);
    Ok(())
}
