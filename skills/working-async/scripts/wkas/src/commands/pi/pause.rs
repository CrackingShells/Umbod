//! `wkas pause <topic>` — flip a topic's STATUS state to `paused`.
//!
//! Implementation deferred to Step 2 of the cmd-pi-lifecycle leaf.

use std::path::Path;

use anyhow::Result;

/// Run the `wkas pause <topic>` command.
///
/// # Errors
///
/// Step-1 placeholder — always returns [`Ok`]. Step 2 wires in the FSM
/// transition + STATUS write + commit.
pub fn run_pause(_topic: &str, _project_root: &Path) -> Result<()> {
    println!("not yet implemented: pause");
    Ok(())
}
