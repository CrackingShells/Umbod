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
use serde_json::{json, Value};

use crate::cli::{OutputMode, QuestionStatusArg, ShowArg};
use crate::commands::shared::questions_view::ShowMode;
use crate::questions::{MutationOutcome, QuestionStatus, QuestionsError};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::render::doc::Field;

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
            "{id} already has an answer; pass --replace to replace or --add to add to it"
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
        QuestionsError::NothingToReplace { id, .. } => UmbodError::Refused(format!(
            "{id} has nothing to replace (no existing answer); omit --replace to fill it"
        )),
        QuestionsError::NothingToAppend { id, .. } => UmbodError::Refused(format!(
            "{id} has nothing to add to (no existing answer); omit --add to fill it"
        )),
        QuestionsError::NoChangeRequested { id, .. } => UmbodError::Refused(format!(
            "{id} requested no change (no prompt or priority given); pass TEXT and/or --priority"
        )),
    }
}

/// The pieces of a `render_summary` success line derived from a single
/// [`MutationOutcome`] — the `(from, to)` transition pair as presentation
/// [`Field`]s, the `{ "id", "from", "to", "detail" }` JSON fragment, and
/// the bare `detail` string.
///
/// Grouping these lets `answer` and `ask` each build a truthful
/// `SummaryArgs` (transition + `details_human` + `details_json`) from
/// one call instead of hand-deriving the pair — the v0.8.1 patch's fix
/// for `render_summary` silently dropping `answer`'s detail string was
/// exactly this kind of hand-derivation drifting out of sync. A future
/// mutation verb that calls [`crate::questions::apply_mutation`] gets
/// the transition "for free" by going through here instead of
/// reinventing the split.
pub struct MutationSummaryParts {
    /// Status before the mutation, as the [`Field::Outcome`] variant
    /// `answer`'s summary already used for question status.
    pub from: Field,
    /// Status after the mutation.
    pub to: Field,
    /// `{ "id": ..., "from": ..., "to": ..., "detail": ... }` — the
    /// `answer` `--json` shape. `ask`'s JSON path never reaches
    /// `render_summary` (see `ask.rs` module docs) so this value is
    /// inert when passed through from there.
    pub details_json: Value,
    /// [`MutationOutcome::detail`], unchanged — the free-form prose to
    /// compose after the transition in `render_summary`.
    pub detail: String,
}

/// Derive [`MutationSummaryParts`] from an [`apply_mutation`][apply]
/// outcome. Both `answer.rs`'s summary and `ask.rs`'s revise/withdraw
/// human/LLM summary call this instead of hand-building the
/// `(from, to)` pair.
///
/// [apply]: crate::questions::apply_mutation
#[must_use]
pub fn mutation_summary_parts(outcome: &MutationOutcome) -> MutationSummaryParts {
    let from_label = outcome.from.label();
    let to_label = outcome.to.label();
    MutationSummaryParts {
        from: Field::Outcome(from_label.to_owned()),
        to: Field::Outcome(to_label.to_owned()),
        details_json: json!({
            "id": outcome.id,
            "from": from_label,
            "to": to_label,
            "detail": outcome.detail,
        }),
        detail: outcome.detail.clone(),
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

/// `umbod questions [-t PATTERN] [-i PATTERN] [--status ...] [--show ...]
/// [--full]` shim — see [`questions::run_questions`].
///
/// Read-only: mutation lives in the `umbod answer` / `umbod ask` verbs
/// (a separate leaf), not here. Translates the CLI-facing
/// [`QuestionStatusArg`]/[`ShowArg`] enums into the handler's internal
/// [`QuestionStatus`]/[`ShowMode`] types — kept as a separate mapping
/// step (mirrors `commands::pi::priority::priority_from_cli`) so the CLI
/// surface and the internal representation can evolve independently.
///
/// # Errors
///
/// Propagates any error from [`questions::run_questions`].
pub fn questions(
    topic: Option<&str>,
    id: Option<&str>,
    status: &[QuestionStatusArg],
    show: Option<ShowArg>,
    full: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let root = cwd_project_root()?;
    let args = questions::QuestionsReadArgs {
        topic_pattern: topic.map(str::to_owned),
        id_pattern: id.map(str::to_owned),
        status: resolve_status_filter(status),
        show: show.map(resolve_show_mode),
        full,
    };
    questions::run_questions(&root, &args, mode, color)
}

/// Translate the raw `--status` CLI values into the resolved
/// [`QuestionStatus`] set. Empty input stays empty (the "unset" marker
/// [`questions::QuestionsReadArgs`] uses for digest-vs-table dispatch);
/// `All` expands to all three real statuses regardless of what else was
/// passed alongside it.
fn resolve_status_filter(raw: &[QuestionStatusArg]) -> Vec<QuestionStatus> {
    if raw.is_empty() {
        return Vec::new();
    }
    if raw.contains(&QuestionStatusArg::All) {
        return vec![
            QuestionStatus::Open,
            QuestionStatus::Answered,
            QuestionStatus::Dismissed,
        ];
    }
    let mut out: Vec<QuestionStatus> = raw
        .iter()
        .filter_map(|s| match s {
            QuestionStatusArg::Open => Some(QuestionStatus::Open),
            QuestionStatusArg::Answered => Some(QuestionStatus::Answered),
            QuestionStatusArg::Dismissed => Some(QuestionStatus::Dismissed),
            QuestionStatusArg::All => None,
        })
        .collect();
    out.dedup();
    out
}

/// Translate the CLI's [`ShowArg`] into the handler's internal
/// [`ShowMode`]. The two enums are isomorphic but live in different
/// modules — see [`resolve_status_filter`]'s doc for why.
const fn resolve_show_mode(arg: ShowArg) -> ShowMode {
    match arg {
        ShowArg::Pair => ShowMode::Pair,
        ShowArg::Question => ShowMode::Question,
        ShowArg::Answer => ShowMode::Answer,
    }
}
