//! LLM-facing handler entry points.
//!
//! Each public function here is what `src/main.rs::dispatch` calls for
//! one LLM-facing subcommand. The thin shims resolve the project root
//! from the current working directory (R01 §"Folder protocol" locks
//! `umbod` to a cwd-rooted CLI) and delegate to a per-subcommand module
//! that holds the real logic. Tests bypass this resolver and call each
//! command's `run_*` entry point with an explicit `project_root`.
//!
//! Every shim accepts a resolved [`OutputMode`] and a [`ColorConfig`]
//! threaded from `dispatch`; the inner `run_*` functions receive these
//! directly to emit their success summaries via the shared formatter.

use crate::cli::{CycleOutcome, OutputMode};
use crate::identity::AuthorOverride;
use crate::questions::QuestionPriority;
use crate::ux::color::ColorConfig;
use anyhow::{Context as _, Result};
use std::path::PathBuf;

pub mod abort_cycle;
pub mod ask;
pub mod begin_cycle;
pub mod diff;
pub mod finish_cycle;
pub mod inbox_ack;

/// Resolve the project root from the process cwd.
///
/// At the CLI layer this is simply the process's current working
/// directory — `umbod` is a cwd-rooted tool by design (R01 §"Folder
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

/// `umbod diff <topic> [--from N] [--to N]` shim — see [`diff::run_diff_to`].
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

/// `umbod begin-cycle <topic> [--resume] [--abort-prior] [--author]` shim
/// — see [`begin_cycle::run_begin_cycle_as`].
///
/// # Errors
///
/// Propagates any error from [`begin_cycle::run_begin_cycle_as`].
pub fn begin_cycle(
    topic: &str,
    resume: bool,
    abort_prior: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    begin_cycle::run_begin_cycle_as(&root, topic, resume, abort_prior, author, mode, color)
}

/// `umbod finish-cycle <topic> --outcome ... --next-decision ... ...` shim
/// — see [`finish_cycle::run_and_print_as`].
///
/// Argument list mirrors the design plan's `umbod finish-cycle` invocation:
/// outcome, next-decision pointer, artifacts, roadmap refs, optional
/// escalation reason, and the `--no-tag` crash-recovery escape. WORKLOG.md
/// is sealed in place (written earlier by `begin-cycle`), not supplied as
/// a flag. `author` overrides the commit author for all cycle-path
/// commits.
///
/// # Errors
///
/// Propagates any error from [`finish_cycle::run_and_print_as`].
#[allow(clippy::too_many_arguments)] // CLI surface mirrors design-plan signature 1:1.
pub fn finish_cycle(
    topic: &str,
    outcome: CycleOutcome,
    next_decision: &str,
    artifacts: &[String],
    roadmap_refs: &[String],
    escalation_reason: Option<&str>,
    no_tag: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    finish_cycle::run_and_print_as(
        &root,
        topic,
        outcome,
        next_decision,
        artifacts,
        roadmap_refs,
        escalation_reason,
        no_tag,
        author,
        mode,
        color,
    )
}

/// `umbod abort-cycle <topic>` shim — see [`abort_cycle::run_abort_cycle`].
///
/// # Errors
///
/// Propagates any error from [`abort_cycle::run_abort_cycle`].
pub fn abort_cycle(topic: &str, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let root = cwd_project_root()?;
    abort_cycle::run_and_print(&root, topic, mode, color)
}

/// `umbod ask [-t topic] [-i id] [TEXT] [--revise|--withdraw] [--priority ...]`
/// shim — see [`ask::run_ask`].
///
/// `priority` arrives already resolved (`--hard` folded in by
/// [`crate::main::resolve_ask_priority`] at the dispatch boundary): this
/// shim itself does no more glue than every other shim in this module
/// (resolve the cwd, wrap the raw fields in the borrowing
/// [`ask::AskRequest`], delegate).
///
/// # Errors
///
/// Propagates any error from [`ask::run_ask`].
#[allow(clippy::too_many_arguments)] // CLI surface mirrors design-plan signature 1:1.
pub fn ask(
    topic: Option<&str>,
    id: Option<&str>,
    text: Option<&str>,
    revise: bool,
    withdraw: bool,
    priority: Option<QuestionPriority>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    let req = ask::AskRequest {
        topic,
        id,
        text,
        revise,
        withdraw,
        priority,
    };
    ask::run_ask(req, &root, mode, color)
}

/// `umbod inbox-ack <topic> --items i1,i2,... [--author]` shim — see
/// [`inbox_ack::run_inbox_ack_as`].
///
/// # Errors
///
/// Propagates any error from [`inbox_ack::run_inbox_ack_as`].
pub fn inbox_ack(
    topic: &str,
    items: &[String],
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    inbox_ack::run_inbox_ack_as(topic, items, &root, author, mode, color)
}
