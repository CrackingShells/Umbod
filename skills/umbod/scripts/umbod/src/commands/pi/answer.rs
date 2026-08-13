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
//! `--clear`. Every other refusal — `--replace`/`--add` with no
//! existing answer to replace/append to, `--dismiss` on an
//! already-dismissed question, `--clear` on a fully-open question, plain
//! answer on an already-answered question — is a target-state
//! precondition enforced by [`apply_mutation`] itself and surfaced via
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

use crate::cli::OutputMode;
use crate::commands::shared::{map_questions_error, mutation_summary_parts};
use crate::cycles::latest_cycle;
use crate::git_ops::assert_head_on_working_branch;
use crate::matcher::{canonicalize_q_id, resolve_topic_pattern, TopicMatchError};
use crate::questions::{
    apply_mutation, AnswerMode, DismissActor, Mutation, MutationContext, MutationOutcome,
};
use crate::topics::enumerate_topics;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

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
/// - [`apply_mutation`] refuses the mutation (already-dismissed,
///   not-open for revise, nothing-to-clear, already-answered,
///   nothing-to-replace, nothing-to-add) or hits an I/O / malformed-file
///   error — mapped via [`crate::commands::shared::map_questions_error`].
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

    let canonical = canonicalize_q_id(id);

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
/// [`SummaryArgs::transition`] (human: coloured; LLM: plain — both
/// COMPOSED with `details_human` by [`render_summary`], not replaced by
/// it) and a `{id, from, to, detail}` `details_json`. Built via
/// [`mutation_summary_parts`] so this call site cannot drift from
/// `ask.rs`'s equivalent summary.
///
/// `details_cap` is set to `120` (a call-site argument, not a shared
/// table-width constant — see the `// EXPLICIT:` note at the call
/// site below) so the human-mode summary line stays terminal-legible
/// even when `outcome.detail` reveals a long previously-dismissed
/// answer (e.g. `--clear`) — canon-mandated ASCII `"..."` truncation,
/// human face only; `--json`/`--format llm` still carry
/// `outcome.detail` in full via `parts.details_json`/the unchanged
/// LLM branch (v0.8.1 patch). `120` is chosen so it never clips the
/// bounded system-generated `default_dismiss_reason` text (117 chars
/// worst case) — the cap exists to bound unbounded USER content (an
/// answer of arbitrary length), not to truncate fixed-format system
/// text that has no legibility gain from being cut.
fn print_answer_summary<W: std::io::Write>(
    outcome: &MutationOutcome,
    verb: &str,
    slug: &str,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let verb_object = format!("{verb} {} in {slug}", outcome.id);
    let parts = mutation_summary_parts(outcome);
    write!(
        out,
        "{}",
        render_summary(SummaryArgs {
            command: "answer",
            topic: Some(slug),
            verb_object: &verb_object,
            details_human: &parts.detail,
            details_json: parts.details_json,
            mode,
            color,
            transition: Some((&parts.from, &parts.to)),
            // EXPLICIT: 120, not `HumanRenderer::DEFAULT_MAX_COL_WIDTH`
            // (60) — a one-line mutation summary shares its line with
            // no neighbouring table columns, so its detail budget can
            // legitimately be wider than a table cell. Two numbers
            // drive 120, not one:
            //   - `--clear`'s fixed prefix `"cleared dismissal;
            //     revealed existing answer: "` is 45 chars; the cap
            //     must leave enough room after it to identify the
            //     revealed (unbounded-length, user-authored) answer.
            //   - `default_dismiss_reason` (questions.rs) is a
            //     BOUNDED, system-generated string: worst case
            //     "dismissed by agent: Question was withdrawn by the
            //     agent on <date>. Last cycle prior to withdrawal
            //     was: cycle-NNNN" = 117 chars. The cap exists to
            //     bound unbounded user content, never to clip fixed-
            //     format system text — truncating it is pure
            //     information loss with no legibility gain. 120
            //     clears 117 with headroom, so every auto-filled
            //     dismiss/withdraw reason renders whole, while
            //     `--clear` still truncates a long answer (now
            //     showing ~72 chars of it instead of ~52). Passed as
            //     an argument at this call site (owner directive: no
            //     new module-level/global constant for this).
            details_cap: Some(120),
        }),
    )?;
    writeln!(out)?;
    Ok(())
}
