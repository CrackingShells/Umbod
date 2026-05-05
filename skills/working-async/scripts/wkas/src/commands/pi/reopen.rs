//! `wkas reopen <topic> --confirm` — flip a closed topic back to `active`.
//!
//! Implementation deferred to Step 2 of the cmd-pi-lifecycle leaf.

use std::path::Path;

use anyhow::Result;

/// Run the `wkas reopen <topic>` command.
///
/// # Errors
///
/// Step-1 placeholder — always returns [`Ok`]. Step 2 wires in the FSM
/// transition + STATUS write + commit and the `--confirm` gate.
pub fn run_reopen(_topic: &str, _project_root: &Path, _confirm: bool) -> Result<()> {
    println!("not yet implemented: reopen");
    Ok(())
}
