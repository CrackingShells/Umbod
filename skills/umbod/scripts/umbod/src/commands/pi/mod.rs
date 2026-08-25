//! PI-facing handler entry points.
//!
//! The thin shims in this module are what `src/main.rs::dispatch` calls.
//! Each shim receives the already-resolved project root (`--project` /
//! `--directory` / cwd default — see `main::resolve_project_root`) from
//! `dispatch` and delegates to a per-subcommand module that does the
//! real work.
//!
//! Every shim accepts a resolved [`OutputMode`] and a [`ColorConfig`]
//! threaded from `dispatch` and forwards them to the inner `run_*`
//! functions, which now route output through the shared
//! [`crate::ux::json::render_summary`] formatter.

use crate::cli::{OutputMode, PriorityLevel, ReportType};
use crate::identity::AuthorOverride;
use crate::ux::color::ColorConfig;
use anyhow::Result;
use std::path::Path;

pub mod ack;
pub mod answer;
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
pub mod validate;

/// `umbod init <topic-slug>` shim — see [`init::run_init`].
///
/// # Errors
///
/// Propagates any error from [`init::run_init_as`].
pub fn init(
    root: &Path,
    topic_slug: &str,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    init::run_init_as(topic_slug, root, author, mode, color)
}

/// `umbod pause <topic>` shim — see [`pause::run_pause`].
///
/// # Errors
///
/// Propagates any error from [`pause::run_pause_as`].
pub fn pause(
    root: &Path,
    topic: &str,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    pause::run_pause_as(topic, root, author, mode, color)
}

/// `umbod resume <topic>` shim — see [`resume::run_resume`].
///
/// # Errors
///
/// Propagates any error from [`resume::run_resume_as`].
pub fn resume(
    root: &Path,
    topic: &str,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    resume::run_resume_as(topic, root, author, mode, color)
}

/// `umbod reopen <topic> --confirm` shim — see [`reopen::run_reopen`].
///
/// # Errors
///
/// Propagates any error from [`reopen::run_reopen_as`].
pub fn reopen(
    root: &Path,
    topic: &str,
    confirm: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    reopen::run_reopen_as(topic, root, confirm, author, mode, color)
}

/// `umbod close <topic>` shim — see [`close::run_close`].
///
/// # Errors
///
/// Propagates any error from [`close::run_close_as`].
pub fn close(
    root: &Path,
    topic: &str,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    close::run_close_as(topic, root, author, mode, color)
}

/// `umbod priority <topic> <level>` shim — see [`priority::run_priority`].
///
/// # Errors
///
/// Propagates any error from [`priority::run_priority_as`].
pub fn priority(
    root: &Path,
    topic: &str,
    level: PriorityLevel,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    priority::run_priority_as(topic, root, level, author, mode, color)
}

/// `umbod status [--detailed]` shim — see [`status::run_status`].
///
/// # Errors
///
/// Propagates any error from [`status::run_status`].
pub fn status(root: &Path, detailed: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    status::run_status(root, detailed, mode, color)
}

/// `umbod show <topic>` shim — see [`show::run_show`].
///
/// # Errors
///
/// Propagates any error from [`show::run_show`].
pub fn show(root: &Path, topic: &str, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    show::run_show(root, topic, mode, color)
}

/// `umbod next [--explain]` shim — see [`next::run_next`].
///
/// # Errors
///
/// Propagates any error from [`next::run_next`].
pub fn next(root: &Path, explain: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    next::run_next(root, explain, mode, color)
}

/// `umbod validate [--fix --confirm]` shim — see
/// [`validate::run_validate_to_with_mode`].
///
/// In no-fix mode with violations, [`process::exit(1)`] is called after the
/// report is flushed to stdout.
///
/// # Errors
///
/// Propagates any error from [`validate::run_validate_to_with_mode`].
pub fn validate(root: &Path, fix: bool, confirm: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    use std::io::Write as _;
    let mut stdout = std::io::stdout();
    let exit_code =
        validate::run_validate_to_with_mode(root, fix, confirm, mode, color, &mut stdout)?;
    if exit_code != 0 {
        let _ = stdout.flush();
        std::process::exit(exit_code);
    }
    Ok(())
}

/// `umbod repair <topic> [--confirm]` shim — see
/// [`repair::run_repair_to_with_mode`].
///
/// # Errors
///
/// Propagates any error from [`repair::run_repair_to_with_mode`].
pub fn repair(root: &Path, topic: &str, confirm: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let mut stdout = std::io::stdout();
    repair::run_repair_to_with_mode(root, topic, confirm, mode, color, &mut stdout)
}

/// `umbod ack <topic>` shim — see [`ack::run_ack`].
///
/// # Errors
///
/// Propagates any error from [`ack::run_ack_as`].
pub fn ack(
    root: &Path,
    topic: &str,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    ack::run_ack_as(topic, root, author, mode, color)
}

/// `umbod inbox <topic> --append "..." [--re-cycle N]` shim — see
/// [`inbox::run_inbox_append`].
///
/// # Errors
///
/// Propagates any error from [`inbox::run_inbox_append`].
pub fn inbox(
    root: &Path,
    topic: &str,
    append: &str,
    re_cycle: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    inbox::run_inbox_append(topic, append, re_cycle, root, mode, color)
}

/// `umbod answer -t PATTERN -i ID [TEXT] [--replace|--add|--dismiss|--clear]`
/// shim — see [`answer::run_answer`].
///
/// # Errors
///
/// Propagates any error from [`answer::run_answer`].
#[allow(clippy::too_many_arguments)]
pub fn answer(
    root: &Path,
    topic_pattern: &str,
    id: &str,
    text: Option<&str>,
    replace: bool,
    add: bool,
    dismiss: bool,
    clear: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    answer::run_answer(
        topic_pattern,
        id,
        text,
        replace,
        add,
        dismiss,
        clear,
        root,
        mode,
        color,
    )
}

/// `umbod search-reports <query> [--topic X] [--type T]` shim — see
/// [`search_reports::run_search_reports`].
///
/// # Errors
///
/// Propagates any error from [`search_reports::run_search_reports`].
pub fn search_reports(
    root: &Path,
    query: &str,
    topic: Option<&str>,
    report_type: Option<ReportType>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    search_reports::run_search_reports(root, query, topic, report_type, mode, color)
}
