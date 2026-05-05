//! `wkas inbox <topic> --append <text> [--re-cycle N]` — atomic
//! `flock`-protected append to a topic's INBOX.md.
//!
//! Filled in by Step 2 of the cmd-pi-signaling leaf.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::topics::enumerate_topics;

/// Run `wkas inbox <topic> --append <text>` against `worktree_root`.
///
/// Step 1 ships a placeholder that resolves the topic via
/// [`enumerate_topics`] only to validate the slug; the real append +
/// `re: cycle-N` formatting lands in Step 2.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or the
/// requested topic is unknown.
pub fn run_inbox_append(
    _topic: &str,
    _text: &str,
    _re_cycle: Option<u32>,
    worktree_root: &Path,
) -> Result<()> {
    let _topics = enumerate_topics(worktree_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", worktree_root.display()))?;
    println!("not yet implemented: inbox");
    Ok(())
}
