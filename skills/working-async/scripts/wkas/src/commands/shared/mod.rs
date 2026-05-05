//! Shared (PI + LLM) handler stubs.
//!
//! Read-side commands routed through this module are also re-surfaced under
//! the PI heading in [`crate::cli`] for discoverability; the canonical
//! implementations will live here once they exist.

use anyhow::Result;

/// `wkas log <topic> [--cycle N]` stub.
pub fn log(_topic: &str, _cycle: Option<u32>) -> Result<()> {
    println!("not yet implemented: log");
    Ok(())
}

/// `wkas questions [--all] [--open] [--answered]` stub.
pub fn questions(_all: bool, _open: bool, _answered: bool) -> Result<()> {
    println!("not yet implemented: questions");
    Ok(())
}
