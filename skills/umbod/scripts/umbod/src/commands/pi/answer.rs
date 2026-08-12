//! `umbod answer -t PATTERN -i ID [TEXT] [--replace|--add|--dismiss|--clear]`
//! — the PI-facing question mutation verb.
//!
//! Companion to `umbod questions` (read-only) and `umbod ask` (agent-side
//! mutation): this is where the PI answers, replaces, dismisses, or
//! clears a question, sharing the family grammar (`-t/--topic`,
//! `-i/--id`, positional `TEXT`, bare-boolean modes) with `umbod ask`
//! and the `pi/inbox.rs` house pattern (branch-alignment gate first,
//! then resolve, then mutate, then render a truthful summary).
//!
//! ## Mode selection
//!
//! Exactly one of the four bare-boolean flags may be set (clap enforces
//! this via the shared `answer_mode` arg group); none set is the
//! default "fill" mode:
//!
//! | Flags       | [`Mutation`]                                    |
//! |-------------|--------------------------------------------------|
//! | (default)   | `Answer { mode: FillOpen, text }`               |
//! | `--replace` | `Answer { mode: Overwrite, text }`              |
//! | `--add`     | `Answer { mode: Append, text }`                 |
//! | `--dismiss` | `Dismiss { reason: text, actor: Pi }`           |
//! | `--clear`   | `Clear`                                          |
//!
//! ## Refusals
//!
//! Two refusals are pure CLI-arg-shape checks, run before any I/O:
//! `TEXT` is required unless `--dismiss`/`--clear`, and forbidden with
//! `--clear`. One refusal needs the question's current state:
//! `--replace` on a question with no existing answer ("nothing to
//! replace"). The remaining refusals — `--dismiss` on an
//! already-dismissed question, `--clear` on a fully-open question, plain
//! answer on an already-answered question — are already enforced by
//! [`apply_mutation`] itself and surfaced via
//! [`crate::commands::shared::map_questions_error`]; this handler does
//! not duplicate those checks.
//!
//! ## Truthful transitions
//!
//! Every success path renders [`MutationOutcome::from`] →
//! [`MutationOutcome::to`] via [`SummaryArgs::transition`] (human,
//! coloured) and a matching `{from, to, detail}` `details_json` —
//! replacing the retired hardcoded `(open → answered)`. `--replace` and
//! `--add` both report `answered → answered` (the status does not
//! change), distinguished instead by the `verb_object` wording.

use std::path::Path;

use anyhow::{Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::cli::OutputMode;
use crate::commands::shared::map_questions_error;
use crate::cycles::latest_cycle;
use crate::git_ops::assert_head_on_working_branch;
use crate::matcher::{resolve_topic_pattern, TopicMatchError};
use crate::questions::{
    apply_mutation, format_q_id, parse_questions, AnswerMode, DismissActor, Mutation,
    MutationContext, MutationOutcome,
};
use crate::topics::enumerate_topics;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};
use crate::ux::render::doc::Field;

/// Run the `umbod answer` command against a project root, writing to
/// stdout.
///
/// # Errors
///
/// See [`run_answer_to`].
#[allow(clippy::too_many_arguments)]
pub fn run_answer(
    topic_pattern: &str,
    id: &str,
    text: Option<&str>,
    replace: bool,
    add: bool,
    dismiss: bool,
    clear: bool,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_answer_to(
        topic_pattern,
        id,
        text,
        replace,
        add,
        dismiss,
        clear,
        project_root,
        mode,
        color,
        &mut stdout,
    )
}

/// Same as [`run_answer`] but writes into the supplied writer.
///
/// `project_root` is the PI's main checkout — the same working-branch
/// convention `umbod inbox`/`umbod priority` use; `QUESTIONS.md` lives
/// under `<project_root>/__threads__/<slug>/`, not a per-topic worktree.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `TEXT` is missing (unless `--dismiss`/`--clear`) or supplied
///   alongside `--clear` (arg-shape refusals, checked before any I/O);
/// - `HEAD` is not on the configured working branch;
/// - topic enumeration fails, or `topic_pattern` does not resolve to
///   exactly one topic (see [`resolve_topic_pattern`]);
/// - `QUESTIONS.md` fails strict parsing;
/// - `--replace` is passed on a question with no existing answer
///   ("nothing to replace");
/// - [`apply_mutation`] refuses the mutation (already-dismissed,
///   not-open for revise, nothing-to-clear, already-answered) or hits
///   an I/O / malformed-file error — mapped via
///   [`crate::commands::shared::map_questions_error`].
#[allow(clippy::too_many_arguments)]
pub fn run_answer_to<W: std::io::Write>(
    topic_pattern: &str,
    id: &str,
    text: Option<&str>,
    replace: bool,
    add: bool,
    dismiss: bool,
    clear: bool,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    // Pure arg-shape refusals first — no I/O needed to detect either.
    if clear && text.is_some() {
        return Err(UmbodError::InvalidArgument(
            "TEXT is forbidden with --clear".to_owned(),
        )
        .into());
    }
    if text.is_none() && !dismiss && !clear {
        return Err(UmbodError::InvalidArgument(
            "TEXT is required unless --dismiss or --clear".to_owned(),
        )
        .into());
    }

    // Branch-alignment gate: PI mutations land on the working branch,
    // same precondition as `umbod inbox`/`umbod priority`.
    let repo = Repository::open(project_root)
        .with_context(|| format!("failed to open git repo at `{}`", project_root.display()))?;
    assert_head_on_working_branch(&repo)?;

    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let resolved = resolve_topic_pattern(&topics, topic_pattern).map_err(map_topic_match_error)?;

    let canonical = canonicalize_id(id);

    // "Nothing to replace" is a handler-level refusal (not modelled in
    // `QuestionsError`): `--replace` only makes sense when an answer
    // already exists to overwrite.
    if replace {
        let questions = parse_questions(&resolved.questions_path).with_context(|| {
            format!(
                "failed to parse QUESTIONS.md for topic `{}`",
                resolved.slug,
            )
        })?;
        let has_answer = questions
            .iter()
            .find(|q| q.id == canonical)
            .is_some_and(|q| q.answer.is_some());
        if !has_answer {
            return Err(UmbodError::Refused(format!(
                "{canonical} has nothing to replace (no existing answer); omit --replace to fill it"
            ))
            .into());
        }
    }

    // EXHAUSTIVE: `answer_mode` is a clap `ArgGroup` of exactly these
    // four booleans, so at most one is `true`; the fifth case (all
    // `false`) is the default fill mode.
    let mutation = if clear {
        Mutation::Clear
    } else if dismiss {
        Mutation::Dismiss {
            reason: text.map(str::to_owned),
            actor: DismissActor::Pi,
        }
    } else if replace {
        Mutation::Answer {
            mode: AnswerMode::Overwrite,
            // INDEX: the arg-shape refusal above guarantees `text` is
            // `Some` whenever we reach a non-dismiss/non-clear branch.
            text: text.expect("TEXT is required outside --dismiss/--clear").to_owned(),
        }
    } else if add {
        Mutation::Answer {
            mode: AnswerMode::Append,
            text: text.expect("TEXT is required outside --dismiss/--clear").to_owned(),
        }
    } else {
        Mutation::Answer {
            mode: AnswerMode::FillOpen,
            text: text.expect("TEXT is required outside --dismiss/--clear").to_owned(),
        }
    };

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let cycle = latest_cycle(resolved).ok().flatten();
    let ctx = MutationContext {
        today: &today,
        cycle,
    };

    let outcome = apply_mutation(&resolved.questions_path, &canonical, mutation, ctx)
        .map_err(|e| map_questions_error(&resolved.slug, e))?;

    print_answer_summary(&outcome, verb_for(replace, add, dismiss, clear), &resolved.slug, mode, color, out)?;
    Ok(())
}

/// Canonicalize a caller-typed id (`Q-1` → `Q-001`) exactly the way
/// [`apply_mutation`] does internally, so the handler's own
/// "nothing-to-replace" lookup targets the same section
/// `apply_mutation` will.
fn canonicalize_id(q_id: &str) -> String {
    q_id.strip_prefix("Q-")
        .and_then(|s| s.parse::<u32>().ok())
        .map(format_q_id)
        .unwrap_or_else(|| q_id.to_owned())
}

/// The verb word used in the printed `verb_object` — distinguishes
/// `--replace` from `--add` even though both report the identical
/// `answered → answered` transition.
const fn verb_for(replace: bool, add: bool, dismiss: bool, clear: bool) -> &'static str {
    if clear {
        "clear"
    } else if dismiss {
        "dismiss"
    } else if replace {
        "replace"
    } else if add {
        "append"
    } else {
        "answer"
    }
}

/// Map a [`TopicMatchError`] to the matching [`UmbodError`] category:
/// no match is a lookup failure, ambiguous is a policy refusal (the PI
/// must disambiguate) — both messages already list every detail
/// (candidates included) via `TopicMatchError`'s own `Display`.
fn map_topic_match_error(err: TopicMatchError) -> UmbodError {
    match err {
        TopicMatchError::NoMatch(_) => UmbodError::NotFound(err.to_string()),
        TopicMatchError::Ambiguous { .. } => UmbodError::Refused(err.to_string()),
    }
}

/// Print the canonical `umbod answer` success summary: `verb_object`
/// carries the mode word + target; the transition renders truthfully
/// from [`MutationOutcome::from`]/[`MutationOutcome::to`] via
/// [`SummaryArgs::transition`] (human, coloured) with a matching
/// `details_human` string for the LLM branch (which never consults
/// `transition`) and a `{id, from, to, detail}` `details_json`.
fn print_answer_summary<W: std::io::Write>(
    outcome: &MutationOutcome,
    verb: &str,
    slug: &str,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let from_label = outcome.from.label();
    let to_label = outcome.to.label();
    let verb_object = format!("{verb} {} in {slug}", outcome.id);
    let details_human = format!("{from_label} → {to_label} — {}", outcome.detail);
    let details_json = json!({
        "id": outcome.id,
        "from": from_label,
        "to": to_label,
        "detail": outcome.detail,
    });
    let from_field = Field::Outcome(from_label.to_owned());
    let to_field = Field::Outcome(to_label.to_owned());
    write!(
        out,
        "{}",
        render_summary(SummaryArgs {
            command: "answer",
            topic: Some(slug),
            verb_object: &verb_object,
            details_human: &details_human,
            details_json,
            mode,
            color,
            transition: Some((&from_field, &to_field)),
        }),
    )?;
    writeln!(out)?;
    Ok(())
}
