//! LLM-facing handler entry points.
//!
//! Each public function here is what `src/main.rs::dispatch` calls for
//! one LLM-facing subcommand. The thin shims resolve the project root
//! from the current working directory (R01 §"Folder protocol" locks
//! `wkas` to a cwd-rooted CLI) and delegate to a per-subcommand module
//! that holds the real logic. Tests bypass this resolver and call each
//! command's `run_*` entry point with an explicit `project_root`.

use crate::cli::CycleOutcome;
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

pub mod begin_cycle;
pub mod diff;
pub mod wake;

/// Resolve the project root from the process cwd.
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

/// `wkas wake [--dry-run]` shim — see [`wake::run_wake`].
///
/// # Errors
///
/// Propagates any error from [`wake::run_wake`].
pub fn wake(dry_run: bool, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    wake::run_wake(&root, dry_run, json)
}

/// `wkas diff <topic> [--from N] [--to N]` shim — see [`diff::run_diff`].
///
/// # Errors
///
/// Propagates any error from [`diff::run_diff`].
pub fn diff(topic: &str, from: Option<u32>, to: Option<u32>, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    diff::run_diff(&root, topic, from, to, json)
}

/// `wkas begin-cycle <topic> [--resume] [--abort-prior]` shim — see
/// [`begin_cycle::run_begin_cycle`].
///
/// # Errors
///
/// Propagates any error from [`begin_cycle::run_begin_cycle`].
pub fn begin_cycle(topic: &str, resume: bool, abort_prior: bool, json: bool) -> Result<()> {
    let root = cwd_project_root()?;
    begin_cycle::run_begin_cycle(&root, topic, resume, abort_prior, json)
}

/// `wkas finish-cycle <topic> --outcome ... --next-decision ... ...` stub.
///
/// Argument list mirrors the design plan's `wkas finish-cycle` invocation:
/// outcome, next-decision pointer, artifacts, roadmap refs, worklog file,
/// optional escalation reason, and the `--no-tag` crash-recovery escape.
///
/// # Errors
///
/// Currently never errors; returns [`Ok`] after printing the
/// scaffold-time placeholder message. Real implementation lands in a
/// later step.
#[allow(clippy::too_many_arguments)] // CLI surface mirrors design-plan signature 1:1.
pub fn finish_cycle(
    _topic: &str,
    _outcome: CycleOutcome,
    _next_decision: &str,
    _artifacts: &[String],
    _roadmap_refs: &[String],
    _worklog_file: &Path,
    _escalation_reason: Option<&str>,
    _no_tag: bool,
) -> Result<()> {
    println!("not yet implemented: finish-cycle");
    Ok(())
}

/// `wkas abort-cycle <topic>` stub.
///
/// # Errors
///
/// Currently never errors; returns [`Ok`] after printing the
/// scaffold-time placeholder message. Real implementation lands in a
/// later step.
pub fn abort_cycle(_topic: &str) -> Result<()> {
    println!("not yet implemented: abort-cycle");
    Ok(())
}

/// `wkas ask <topic> "<question>"` stub.
///
/// # Errors
///
/// Currently never errors; returns [`Ok`] after printing the
/// scaffold-time placeholder message.
pub fn ask(_topic: &str, _question: &str) -> Result<()> {
    println!("not yet implemented: ask");
    Ok(())
}

/// `wkas inbox-ack <topic> --items i1,i2,...` stub.
///
/// # Errors
///
/// Currently never errors; returns [`Ok`] after printing the
/// scaffold-time placeholder message.
pub fn inbox_ack(_topic: &str, _items: &[String]) -> Result<()> {
    println!("not yet implemented: inbox-ack");
    Ok(())
}
