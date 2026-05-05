//! Shared (PI + LLM) handler stubs.
//!
//! Read-side commands routed through this module are also re-surfaced under
//! the PI heading in [`crate::cli`] for discoverability; the canonical
//! implementations will live here once they exist.

use anyhow::{Context as _, Result};

pub mod log;
pub mod questions;

/// Resolve project root for shared subcommand dispatch — mirrors
/// `commands::pi::cwd_project_root`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] if [`std::env::current_dir`] fails.
fn cwd_project_root() -> Result<std::path::PathBuf> {
    std::env::current_dir().context("failed to read current working directory")
}

/// `wkas log <topic> [--cycle N]` shim — see [`log::run_log`].
///
/// # Errors
///
/// Propagates any error from [`log::run_log`].
pub fn log(topic: &str, cycle: Option<u32>, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    log::run_log(&root, topic, cycle, json)
}

/// `wkas questions [--all | --topic X] [--open | --answered]` shim —
/// see [`questions::run_questions`].
///
/// # Errors
///
/// Propagates any error from [`questions::run_questions`].
pub fn questions(
    all: bool,
    topic: Option<&str>,
    open: bool,
    answered: bool,
    json: bool,
    no_color: bool,
) -> Result<()> {
    let root = cwd_project_root()?;
    questions::run_questions(&root, all, topic, open, answered, json, no_color)
}
