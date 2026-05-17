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

pub mod ack;
pub mod asks;
pub mod close;
pub mod inbox;
pub mod init;
pub mod next;
pub mod pause;
pub mod priority;
pub mod reopen;
pub mod repair;
pub mod resume;
pub mod search_reports;
pub mod show;
mod state_change;
pub mod status;
pub(crate) mod style;
pub mod validate;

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
pub fn init(topic_slug: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    init::run_init(topic_slug, &root, json)
}

/// `wkas pause <topic>` shim — see [`pause::run_pause`].
///
/// # Errors
///
/// Propagates any error from [`pause::run_pause`].
pub fn pause(topic: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    pause::run_pause(topic, &root, json)
}

/// `wkas resume <topic>` shim — see [`resume::run_resume`].
///
/// # Errors
///
/// Propagates any error from [`resume::run_resume`].
pub fn resume(topic: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    resume::run_resume(topic, &root, json)
}

/// `wkas reopen <topic> --confirm` shim — see [`reopen::run_reopen`].
///
/// # Errors
///
/// Propagates any error from [`reopen::run_reopen`].
pub fn reopen(topic: &str, confirm: bool, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    reopen::run_reopen(topic, &root, confirm, json)
}

/// `wkas close <topic>` shim — see [`close::run_close`].
///
/// # Errors
///
/// Propagates any error from [`close::run_close`].
pub fn close(topic: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    close::run_close(topic, &root, json)
}

/// `wkas priority <topic> <level>` shim — see [`priority::run_priority`].
///
/// # Errors
///
/// Propagates any error from [`priority::run_priority`].
pub fn priority(topic: &str, level: PriorityLevel, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    priority::run_priority(topic, &root, level, json)
}

/// `wkas status [--detailed]` shim — see [`status::run_status`].
///
/// # Errors
///
/// Propagates any error from [`status::run_status`].
pub fn status(detailed: bool, json: bool, no_color: bool) -> Result<()> {
    let root = cwd_project_root()?;
    status::run_status(&root, detailed, json, no_color)
}

/// `wkas show <topic>` shim — see [`show::run_show`].
///
/// # Errors
///
/// Propagates any error from [`show::run_show`].
pub fn show(topic: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    show::run_show(&root, topic, json)
}

/// `wkas asks` shim — see [`asks::run_asks`].
///
/// # Errors
///
/// Propagates any error from [`asks::run_asks`].
pub fn asks(json: bool, no_color: bool) -> Result<()> {
    let root = cwd_project_root()?;
    asks::run_asks(&root, json, no_color)
}

/// `wkas next [--explain]` shim — see [`next::run_next`].
///
/// # Errors
///
/// Propagates any error from [`next::run_next`].
pub fn next(explain: bool, json: bool, no_color: bool) -> Result<()> {
    let root = cwd_project_root()?;
    next::run_next(&root, explain, json, no_color)
}

/// `wkas validate [--fix --confirm]` shim — see [`validate::run_validate`].
///
/// # Errors
///
/// Propagates any error from [`validate::run_validate`]. In no-fix
/// mode an error indicates that violations remain; the binary's
/// outer harness translates this into exit code 1.
pub fn validate(fix: bool, confirm: bool, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    validate::run_validate(&root, fix, confirm, json)
}

/// `wkas repair <topic> [--confirm]` shim — see [`repair::run_repair`].
///
/// # Errors
///
/// Propagates any error from [`repair::run_repair`].
pub fn repair(topic: &str, confirm: bool, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    repair::run_repair(&root, topic, confirm, json)
}

/// `wkas ack <topic>` shim — see [`ack::run_ack`].
///
/// # Errors
///
/// Propagates any error from [`ack::run_ack`].
pub fn ack(topic: &str, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    ack::run_ack(topic, &root, json)
}

/// `wkas inbox <topic> --append "..." [--re-cycle N]` shim — see
/// [`inbox::run_inbox_append`].
///
/// # Errors
///
/// Propagates any error from [`inbox::run_inbox_append`].
pub fn inbox(topic: &str, append: &str, re_cycle: Option<u32>, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    inbox::run_inbox_append(topic, append, re_cycle, &root, json)
}

/// `wkas search-reports <query> [--topic X] [--type T]` shim — see
/// [`search_reports::run_search_reports`].
///
/// # Errors
///
/// Propagates any error from [`search_reports::run_search_reports`].
pub fn search_reports(
    query: &str,
    topic: Option<&str>,
    report_type: Option<ReportType>,
    json: bool,
) -> Result<()> {
    let root = cwd_project_root()?;
    search_reports::run_search_reports(&root, query, topic, report_type, json)
}
