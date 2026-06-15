//! `wkas reopen <topic> --confirm` — flip a closed topic back to `active`.
//!
//! Wraps the [`crate::state::Trigger::WkasReopen`] FSM edge. The
//! `--confirm` flag is required at the CLI surface to prevent
//! accidental reopen — without it, the handler returns an error
//! pointing the PI at the flag.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commands::pi::state_change::{apply_state_change, print_state_change_summary};
use crate::git_ops::assert_head_on_main;
use crate::state::Trigger;
use crate::ux::color::ColorConfig;

/// Run the `wkas reopen <topic> --confirm` command inside the topic's
/// worktree. On success a one-line summary is printed (human or JSON
/// form depending on `mode`).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `confirm == false` (`--confirm` is required for reopen);
/// - the topic is not in state `closed` (FSM rejects the transition);
/// - STATUS is missing/malformed or any libgit2 / I/O failure.
pub fn run_reopen(topic: &str, worktree_root: &Path, confirm: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    // Runs before the --confirm check so a misplaced invocation is
    // diagnosed by `main`-vs-current branch, not by a missing flag.
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_main(&repo)?;
    if !confirm {
        return Err(anyhow!("wkas reopen requires --confirm"));
    }
    let (from, to) = apply_state_change(worktree_root, topic, Trigger::WkasReopen)?;
    print_state_change_summary("reopen", topic, from, to, mode, color);
    Ok(())
}
