//! LLM-facing handler entry points.
//!
//! Each public function here is what `src/main.rs::dispatch` calls for
//! one LLM-facing subcommand. The thin shims resolve the project root
//! from the current working directory (R01 §"Folder protocol" locks
//! `wkas` to a cwd-rooted CLI) and delegate to a per-subcommand module
//! that holds the real logic. Tests bypass this resolver and call each
//! command's `run_*` entry point with an explicit `project_root`.
//!
//! Every shim now accepts a resolved [`OutputMode`] and a [`ColorConfig`]
//! threaded from `dispatch`; the inner `run_*` functions continue to
//! receive `json: bool` derived from those values, so their call sites
//! and tests do not change.

use crate::cli::{CycleOutcome, OutputMode};
use crate::ux::color::ColorConfig;
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

pub mod abort_cycle;
pub mod ask;
pub mod begin_cycle;
pub mod diff;
pub mod finish_cycle;
pub mod inbox_ack;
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

/// Derive `json: bool` from the resolved [`OutputMode`].
///
/// `Json` mode → `true`; all other modes → `false`. Bridges the new
/// `OutputMode`-based dispatch into the existing `json: bool` handler
/// parameters until the sweep leaves migrate fully.
#[inline]
fn is_json(mode: OutputMode) -> bool {
    matches!(mode, OutputMode::Json)
}

/// `wkas wake [--dry-run]` shim — see [`wake::run_wake_to`].
///
/// # Errors
///
/// Propagates any error from [`wake::run_wake_to`].
pub fn wake(dry_run: bool, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let root = cwd_project_root()?;
    let mut stdout = std::io::stdout();
    wake::run_wake_to(&root, dry_run, mode, color, &mut stdout)
}

/// `wkas diff <topic> [--from N] [--to N]` shim — see [`diff::run_diff_to`].
///
/// # Errors
///
/// Propagates any error from [`diff::run_diff_to`].
pub fn diff(
    topic: &str,
    from: Option<u32>,
    to: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    let mut stdout = std::io::stdout();
    diff::run_diff_to(&root, topic, from, to, mode, color, &mut stdout)
}

/// `wkas begin-cycle <topic> [--resume] [--abort-prior]` shim — see
/// [`begin_cycle::run_begin_cycle`].
///
/// # Errors
///
/// Propagates any error from [`begin_cycle::run_begin_cycle`].
pub fn begin_cycle(
    topic: &str,
    resume: bool,
    abort_prior: bool,
    mode: OutputMode,
    _color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    begin_cycle::run_begin_cycle(&root, topic, resume, abort_prior, is_json(mode))
}

/// `wkas finish-cycle <topic> --outcome ... --next-decision ... ...` shim
/// — see [`finish_cycle::run_finish_cycle`].
///
/// Argument list mirrors the design plan's `wkas finish-cycle` invocation:
/// outcome, next-decision pointer, artifacts, roadmap refs, worklog file,
/// optional escalation reason, and the `--no-tag` crash-recovery escape.
///
/// # Errors
///
/// Propagates any error from [`finish_cycle::run_finish_cycle`].
#[allow(clippy::too_many_arguments)] // CLI surface mirrors design-plan signature 1:1.
pub fn finish_cycle(
    topic: &str,
    outcome: CycleOutcome,
    next_decision: &str,
    artifacts: &[String],
    roadmap_refs: &[String],
    worklog_file: &Path,
    escalation_reason: Option<&str>,
    no_tag: bool,
    mode: OutputMode,
    _color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    finish_cycle::run_and_print(
        &root,
        topic,
        outcome,
        next_decision,
        artifacts,
        roadmap_refs,
        worklog_file,
        escalation_reason,
        no_tag,
        is_json(mode),
    )
}

/// `wkas abort-cycle <topic>` shim — see [`abort_cycle::run_abort_cycle`].
///
/// # Errors
///
/// Propagates any error from [`abort_cycle::run_abort_cycle`].
pub fn abort_cycle(topic: &str, mode: OutputMode, _color: &ColorConfig) -> Result<()> {
    let root = cwd_project_root()?;
    abort_cycle::run_and_print(&root, topic, is_json(mode))
}

/// `wkas ask <topic> "<question>" [--hard]` shim — see [`ask::run_ask`].
///
/// `hard` mirrors the clap flag: `false` (default) records the question
/// as soft (cycle keeps running); `true` records it as hard so the next
/// `wkas wake` flips the topic to `blocked`.
///
/// # Errors
///
/// Propagates any error from [`ask::run_ask`].
pub fn ask(
    topic: &str,
    question: &str,
    hard: bool,
    mode: OutputMode,
    _color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    ask::run_ask(topic, question, hard, &root, is_json(mode))
}

/// `wkas inbox-ack <topic> --items i1,i2,...` shim — see
/// [`inbox_ack::run_inbox_ack`].
///
/// # Errors
///
/// Propagates any error from [`inbox_ack::run_inbox_ack`].
pub fn inbox_ack(
    topic: &str,
    items: &[String],
    mode: OutputMode,
    _color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    inbox_ack::run_inbox_ack(topic, items, &root, is_json(mode))
}
