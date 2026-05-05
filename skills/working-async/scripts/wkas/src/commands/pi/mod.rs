//! PI-facing handler entry points.
//!
//! The thin shims in this module are what `src/main.rs::dispatch` calls.
//! Each shim resolves the project root from the current working
//! directory (the design plan locks `wkas` to a non-interactive,
//! cwd-rooted CLI) and delegates to a per-subcommand module that does
//! the real work.
//!
//! The PI lifecycle commands (`init`, `pause`, `resume`, `reopen`,
//! `close`, `priority`) have full implementations in their named
//! sibling modules. Read-side and signaling shims still print
//! `not yet implemented: <name>` until later leaves wire them in.

use crate::cli::{PriorityLevel, ReportType};
use anyhow::{Context as _, Result};
use std::path::PathBuf;

pub mod close;
pub mod init;
pub mod pause;
pub mod priority;
pub mod reopen;
pub mod resume;
mod state_change;

/// Resolve the project root for a `wkas` subcommand invocation.
///
/// At the CLI layer this is simply the process's current working
/// directory — `wkas` is a cwd-rooted tool by design (R01 §"Folder
/// protocol"). Tests bypass this resolver and call each command's
/// `run_*` entry point with an explicit `project_root` so they can
/// operate inside a `tempfile::tempdir()`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] if [`std::env::current_dir`] fails (e.g.
/// the cwd was deleted out from under the process).
fn cwd_project_root() -> Result<PathBuf> {
    std::env::current_dir().context("failed to read current working directory")
}

/// `wkas init <topic-slug>` shim — see [`init::run_init`].
///
/// # Errors
///
/// Propagates any error from [`init::run_init`].
pub fn init(topic_slug: &str) -> Result<()> {
    let root = cwd_project_root()?;
    init::run_init(topic_slug, &root)
}

/// `wkas pause <topic>` shim — see [`pause::run_pause`].
///
/// # Errors
///
/// Propagates any error from [`pause::run_pause`].
pub fn pause(topic: &str) -> Result<()> {
    let root = cwd_project_root()?;
    pause::run_pause(topic, &root)
}

/// `wkas resume <topic>` shim — see [`resume::run_resume`].
///
/// # Errors
///
/// Propagates any error from [`resume::run_resume`].
pub fn resume(topic: &str) -> Result<()> {
    let root = cwd_project_root()?;
    resume::run_resume(topic, &root)
}

/// `wkas reopen <topic> --confirm` shim — see [`reopen::run_reopen`].
///
/// # Errors
///
/// Propagates any error from [`reopen::run_reopen`].
pub fn reopen(topic: &str, confirm: bool) -> Result<()> {
    let root = cwd_project_root()?;
    reopen::run_reopen(topic, &root, confirm)
}

/// `wkas close <topic>` shim — see [`close::run_close`].
///
/// # Errors
///
/// Propagates any error from [`close::run_close`].
pub fn close(topic: &str) -> Result<()> {
    let root = cwd_project_root()?;
    close::run_close(topic, &root)
}

/// `wkas priority <topic> <level>` shim — see [`priority::run_priority`].
///
/// # Errors
///
/// Propagates any error from [`priority::run_priority`].
pub fn priority(topic: &str, level: PriorityLevel) -> Result<()> {
    let root = cwd_project_root()?;
    priority::run_priority(topic, &root, level)
}

/// `wkas status [--detailed]` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible; a later leaf wires the
/// real implementation in.
pub fn status(_detailed: bool) -> Result<()> {
    println!("not yet implemented: status");
    Ok(())
}

/// `wkas show <topic>` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn show(_topic: &str) -> Result<()> {
    println!("not yet implemented: show");
    Ok(())
}

/// `wkas asks` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn asks() -> Result<()> {
    println!("not yet implemented: asks");
    Ok(())
}

/// `wkas next [--explain]` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn next(_explain: bool) -> Result<()> {
    println!("not yet implemented: next");
    Ok(())
}

/// `wkas validate [--fix --confirm]` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn validate(_fix: bool, _confirm: bool) -> Result<()> {
    println!("not yet implemented: validate");
    Ok(())
}

/// `wkas repair <topic>` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn repair(_topic: &str) -> Result<()> {
    println!("not yet implemented: repair");
    Ok(())
}

/// `wkas ack <topic>` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn ack(_topic: &str) -> Result<()> {
    println!("not yet implemented: ack");
    Ok(())
}

/// `wkas inbox <topic> --append "..." [--re-cycle N]` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn inbox(_topic: &str, _append: &str, _re_cycle: Option<u32>) -> Result<()> {
    println!("not yet implemented: inbox");
    Ok(())
}

/// `wkas search-reports <query> [--topic X] [--type T]` stub.
///
/// # Errors
///
/// At scaffold time this handler is infallible.
pub fn search_reports(
    _query: &str,
    _topic: Option<&str>,
    _report_type: Option<ReportType>,
) -> Result<()> {
    println!("not yet implemented: search-reports");
    Ok(())
}
