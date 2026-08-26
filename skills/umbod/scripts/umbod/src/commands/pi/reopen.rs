//! `umbod reopen <topic> --confirm` — flip a closed topic back to `active`.
//!
//! Wraps the [`crate::state::Trigger::UmbodReopen`] FSM edge. The
//! `--confirm` flag is required at the CLI surface to prevent
//! accidental reopen — without it, the handler returns an error
//! pointing the PI at the flag.

use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_working_branch;
use crate::identity::AuthorOverride;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;

/// Run the `umbod reopen <topic> --confirm` command with no author
/// override.
///
/// Back-compat shim used by tests; delegates to [`run_reopen_as`] with
/// `author = None` so existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_reopen_as`].
#[allow(dead_code)]
pub fn run_reopen(topic: &str, worktree_root: &Path, confirm: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_reopen_as(topic, worktree_root, confirm, None, mode, color)
}

/// Run the `umbod reopen <topic> --confirm` command with an optional
/// author override.
///
/// `author` overrides the resolved PI identity on the state-change
/// commit; `None` falls back to `user.*` (or the synthetic `umbod`
/// fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `confirm == false` (`--confirm` is required for reopen);
/// - the topic is not in state `closed` (FSM rejects the transition);
/// - STATUS is missing/malformed or any libgit2 / I/O failure.
pub fn run_reopen_as(
    topic: &str,
    worktree_root: &Path,
    confirm: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    // Runs before the --confirm check so a misplaced invocation is
    // diagnosed by `main`-vs-current branch, not by a missing flag.
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_working_branch(&repo)?;
    if !confirm {
        return Err(UmbodError::Refused("umbod reopen requires --confirm".to_owned()).into());
    }
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::UmbodReopen, author)?;
    print_state_change_summary("reopen", topic, from, to, mode, color);
    Ok(())
}
