//! Shared (PI + LLM) handler stubs.
//!
//! Read-side commands routed through this module are also re-surfaced under
//! the PI heading in [`crate::cli`] for discoverability; the canonical
//! implementations will live here once they exist.

use anyhow::{Context as _, Result};

use crate::questions::QuestionsError;
use crate::ux::error::WkasError;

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

/// Map a [`QuestionsError`] to a [`WkasError`] for the questions
/// write-path handler.
///
/// Malformed-file variants (`MissingPrompt` / `MissingAnswer` /
/// `DuplicateId` / `MalformedId`) become `SchemaInvalid` with a
/// hint to run `wkas validate` and `wkas repair`. `Io` becomes
/// `IoError`. `AlreadyAnswered` becomes `Refused`.
/// `QuestionNotFound` becomes `NotFound`.
pub fn map_questions_error(topic: &str, err: QuestionsError) -> WkasError {
    // EXHAUSTIVE: every QuestionsError variant maps to exactly one
    // WkasError category. New parser variants must be added here.
    match err {
        QuestionsError::MissingPrompt { .. }
        | QuestionsError::MissingAnswer { .. }
        | QuestionsError::DuplicateId { .. }
        | QuestionsError::MalformedId { .. } => WkasError::SchemaInvalid(format!(
            "{err}. Run 'wkas validate {topic}' then 'wkas repair {topic}'."
        )),
        QuestionsError::Io { path, source } => {
            WkasError::IoError(format!("I/O error on {path}: {source}"))
        }
        QuestionsError::AlreadyAnswered { id, .. } => WkasError::Refused(format!(
            "{id} already has an answer; pass --overwrite to replace or --append to add to it"
        )),
        QuestionsError::QuestionNotFound { path, id } => {
            WkasError::NotFound(format!("question {id} not found in {path}"))
        }
    }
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

/// `wkas questions [--all | --topic X] [--open | --answered]
/// [--id Q-NNN --answer TEXT [--overwrite | --append]]` shim —
/// see [`questions::run_questions`].
///
/// # Errors
///
/// Propagates any error from [`questions::run_questions`].
#[allow(clippy::too_many_arguments)]
pub fn questions(
    all: bool,
    topic: Option<&str>,
    open: bool,
    answered: bool,
    id: Option<&str>,
    answer: Option<&str>,
    overwrite: bool,
    append: bool,
    json: bool,
    no_color: bool,
) -> Result<()> {
    let root = cwd_project_root()?;
    questions::run_questions(&root, all, topic, open, answered, id, answer, overwrite, append, json, no_color)
}
