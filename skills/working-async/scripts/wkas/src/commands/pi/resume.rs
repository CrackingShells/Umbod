//! `wkas resume <topic>` — exit `paused` or `stalled` back to `active`.
//!
//! Implementation deferred to Step 2 of the cmd-pi-lifecycle leaf.

use std::path::Path;

use anyhow::Result;

/// Run the `wkas resume <topic>` command.
///
/// # Errors
///
/// Step-1 placeholder — always returns [`Ok`]. Step 2 wires in the FSM
/// transition + STATUS write + commit.
pub fn run_resume(_topic: &str, _project_root: &Path) -> Result<()> {
    println!("not yet implemented: resume");
    Ok(())
}
