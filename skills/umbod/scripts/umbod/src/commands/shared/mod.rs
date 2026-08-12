//! Shared (PI + LLM) handler stubs.
//!
//! Read-side commands routed through this module are also re-surfaced under
//! the PI heading in [`crate::cli`] for discoverability; the canonical
//! implementations will live here once they exist.
//!
//! Every shim accepts a resolved [`OutputMode`] and a [`ColorConfig`]
//! threaded from `dispatch`; the inner `run_*` functions receive those
//! values directly.

use anyhow::{Context as _, Result};

use crate::cli::OutputMode;
use crate::questions::QuestionsError;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;

pub mod log;
pub mod questions;
pub mod questions_view;

/// Resolve project root for shared subcommand dispatch — mirrors
/// `commands::pi::cwd_project_root`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] if [`std::env::current_dir`] fails.
fn cwd_project_root() -> Result<std::path::PathBuf> {
    std::env::current_dir().context("failed to read current working directory")
}

/// Map a [`QuestionsError`] to a [`UmbodError`] for the questions
/// write-path handler.
///
/// Malformed-file variants (`MissingPrompt` / `MissingAnswer` /
/// `DuplicateId` / `MalformedId`) become `SchemaInvalid` with a
/// hint to run `umbod validate` and `umbod repair`. `Io` becomes
/// `IoError`. `AlreadyAnswered` / `AlreadyDismissed` / `NotOpen` /
/// `NothingToClear` become `Refused` (policy refusals on the
/// question's current state). `QuestionNotFound` becomes `NotFound`.
pub fn map_questions_error(topic: &str, err: QuestionsError) -> UmbodError {
    // EXHAUSTIVE: every QuestionsError variant maps to exactly one
    // UmbodError category. New parser variants must be added here.
    match err {
        QuestionsError::MissingPrompt { .. }
        | QuestionsError::MissingAnswer { .. }
        | QuestionsError::DuplicateId { .. }
        | QuestionsError::MalformedId { .. } => UmbodError::SchemaInvalid(format!(
            "{err}. Run 'umbod validate {topic}' then 'umbod repair {topic}'."
        )),
        QuestionsError::Io { path, source } => {
            UmbodError::IoError(format!("I/O error on {path}: {source}"))
        }
        QuestionsError::AlreadyAnswered { id, .. } => UmbodError::Refused(format!(
            "{id} already has an answer; pass --overwrite to replace or --append to add to it"
        )),
        QuestionsError::QuestionNotFound { path, id } => {
            UmbodError::NotFound(format!("question {id} not found in {path}"))
        }
        QuestionsError::AlreadyDismissed { id, .. } => {
            UmbodError::Refused(format!("{id} is already dismissed"))
        }
        QuestionsError::NotOpen { id, current, .. } => UmbodError::Refused(format!(
            "{id} is not open (current status: {current}); revise only applies to open questions"
        )),
        QuestionsError::NothingToClear { id, .. } => {
            UmbodError::Refused(format!("{id} has nothing to clear (no dismissal or answer present)"))
        }
    }
}

/// `umbod log <topic> [--cycle N]` shim — see [`log::run_log`].
///
/// # Errors
///
/// Propagates any error from [`log::run_log`].
pub fn log(topic: &str, cycle: Option<u32>, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let root = cwd_project_root()?;
    log::run_log(&root, topic, cycle, mode, color)
}

/// `umbod questions [--all | --topic X] [--open | --answered] [--full]`
/// shim — see [`questions::run_questions`].
///
/// Read-only: mutation lives in the `umbod answer` / `umbod ask` verbs
/// (a separate leaf), not here.
///
/// # Errors
///
/// Propagates any error from [`questions::run_questions`].
pub fn questions(
    all: bool,
    topic: Option<&str>,
    open: bool,
    answered: bool,
    full: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    questions::run_questions(&root, all, topic, open, answered, full, mode, color)
}
