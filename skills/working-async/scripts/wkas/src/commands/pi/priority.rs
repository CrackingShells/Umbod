//! `wkas priority <topic> <level>` — update STATUS priority field.
//!
//! Implementation deferred to Step 3 of the cmd-pi-lifecycle leaf.

use std::path::Path;

use anyhow::Result;

use crate::cli::PriorityLevel;

/// Run the `wkas priority <topic> <level>` command.
///
/// # Errors
///
/// Step-1 placeholder — always returns [`Ok`]. Step 3 wires in the
/// STATUS read + write + commit.
pub fn run_priority(
    _topic: &str,
    _project_root: &Path,
    _level: PriorityLevel,
) -> Result<()> {
    println!("not yet implemented: priority");
    Ok(())
}
