//! `umbod ask` — create, revise, or withdraw a QUESTIONS.md entry.
//!
//! Three modes, dispatched on `req.revise` / `req.withdraw`:
//!
//! 1. **Create** (neither flag set): atomically appends a new question
//!    via [`append_question`], minting the next `Q-NNN`. Priority
//!    defaults to [`QuestionPriority::Soft`] when `req.priority` is
//!    `None`.
//! 2. **Revise** (`req.revise`): edits the prompt and/or priority of an
//!    existing question via [`apply_mutation`]'s [`Mutation::Revise`].
//!    `apply_mutation` itself refuses on a non-open question
//!    ([`crate::questions::QuestionsError::NotOpen`]).
//! 3. **Withdraw** (`req.withdraw`): the agent's own retraction of an
//!    existing question via [`apply_mutation`]'s [`Mutation::Dismiss`]
//!    with [`DismissActor::Agent`]. Unlike `Revise`, `apply_mutation`'s
//!    `Dismiss` branch does NOT itself gate on open status (a PI
//!    dismissing an already-answered stale question is a legitimate use
//!    of the same mutation) — [`require_open`] enforces the
//!    agent-withdraw-is-open-only policy at this handler instead.
//!
//! `-t/--topic` is optional in all three modes: [`resolve_topic`]
//! resolves an explicit pattern via [`resolve_topic_pattern`], or (when
//! absent) infers the topic from a `topic/<slug>` HEAD checkout via
//! [`topic_slug_from_head`]. Inference never guesses silently — a HEAD
//! that is not on a `topic/*` branch is a hard error demanding `-t`.
//!
//! `--hard` is folded into `req.priority` by the CLI-dispatch boundary
//! (`crate::main::resolve_ask_priority`), not here — this module only
//! ever sees the resolved [`QuestionPriority`].

use std::path::Path;

use anyhow::{Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::shared::{map_questions_error, mutation_summary_parts};
use crate::cycles::latest_cycle;
use crate::git_ops::topic_slug_from_head;
use crate::matcher::{canonicalize_q_id, resolve_topic_pattern, TopicMatchError};
use crate::questions::{
    append_question, apply_mutation, parse_questions, DismissActor, Mutation, MutationContext,
    MutationOutcome, QuestionPriority,
};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// Borrowing, mode-agnostic view of `umbod ask`'s CLI inputs.
///
/// Mirrors [`crate::cli::Command::Ask`] one-for-one, minus `--hard`
/// (folded into `priority` by the dispatch boundary — see the module
/// docs).
#[derive(Debug, Clone, Copy)]
pub struct AskRequest<'a> {
    /// Topic slug or pattern; `None` triggers HEAD inference (see
    /// [`resolve_topic`]).
    pub topic: Option<&'a str>,
    /// Target question id. Only read in revise/withdraw mode; clap's
    /// `requires`/`conflicts_with` wiring on `Command::Ask` guarantees
    /// it is `Some` there and rejects it in create mode.
    pub id: Option<&'a str>,
    /// Question text (create mode, guaranteed `Some` by clap), revised
    /// prompt (revise, optional), or withdrawal reason (withdraw,
    /// optional — auto-fills when omitted).
    pub text: Option<&'a str>,
    /// `--revise` mode selected.
    pub revise: bool,
    /// `--withdraw` mode selected.
    pub withdraw: bool,
    /// Explicit priority override for create/revise. `None` means "use
    /// the mode default" in create mode (soft) or "leave unchanged" in
    /// revise mode. Always `None` in withdraw mode (clap rejects
    /// `--priority --withdraw`).
    pub priority: Option<QuestionPriority>,
}

/// JSON output schema for `umbod ask` in create mode.
///
/// Mirrors the leaf spec's `{ "q_id": "Q-NNN", "topic": "<slug>",
/// "priority": "soft"|"hard" }` shape. Field order matches the
/// declaration order; `serde_json` emits keys in struct order.
#[derive(Debug, Clone, Serialize)]
pub struct AskOutput {
    /// The newly minted Q-ID (e.g. `Q-001`).
    pub q_id: String,
    /// The topic slug that received the question.
    pub topic: String,
    /// Priority recorded for this question — `"soft"` or `"hard"`. The
    /// agent uses this to confirm what was actually written to disk.
    pub priority: &'static str,
}

/// JSON output schema for `umbod ask --revise` / `umbod ask --withdraw`.
#[derive(Debug, Clone, Serialize)]
pub struct AskMutationOutput {
    /// Canonical Q-ID (e.g. `Q-001`).
    pub q_id: String,
    /// The topic slug the question belongs to.
    pub topic: String,
    /// `"revise"` or `"withdraw"`.
    pub mode: &'static str,
    /// Status before the mutation (`"open"`, `"answered"`, `"dismissed"`).
    pub from: String,
    /// Status after the mutation.
    pub to: String,
    /// Human-readable summary of what changed.
    pub detail: String,
}

/// Run the `umbod ask` command end-to-end (create, revise, or withdraw).
///
/// `project_root` is the project / worktree root; tests bypass the cwd
/// resolver in [`crate::commands::llm`] and pass an explicit
/// `tempfile::tempdir()` path here.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing or a sibling
///   `STATUS.md` is malformed);
/// - `req.topic` does not resolve to exactly one topic
///   ([`TopicMatchError::NoMatch`] / [`TopicMatchError::Ambiguous`]);
/// - `req.topic` is `None` and HEAD is not on a `topic/<slug>` branch
///   (or the repo cannot be opened at all);
/// - reading `cycles/` to resolve [`latest_cycle`] fails (other than
///   `NotFound`, treated as "no cycles yet");
/// - (withdraw only) the target question is not open ([`require_open`]);
/// - [`append_question`] / [`apply_mutation`] fail (parse error on a
///   malformed `QUESTIONS.md`, unknown id, non-open revise, already-
///   dismissed withdraw, or any I/O error during the atomic write);
/// - JSON serialization fails (essentially impossible for these closed
///   schemas).
pub fn run_ask(
    req: AskRequest<'_>,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let topic = resolve_topic(&topics, req.topic, project_root)?;

    if req.revise || req.withdraw {
        run_mutation(&req, topic, mode, color)
    } else {
        run_create(&req, topic, mode, color)
    }
}

/// Resolve the target topic for `umbod ask`.
///
/// - `topic_arg = Some(pattern)`: resolved via [`resolve_topic_pattern`]
///   (exact slug, glob, or substring; ambiguity lists every candidate).
/// - `topic_arg = None`: inferred from HEAD via [`topic_slug_from_head`].
///   A repo that cannot be opened folds into the same outcome as a
///   detached/non-topic HEAD — either way the caller must pass `-t`
///   explicitly. This function never guesses a topic; every path either
///   resolves to exactly one topic or returns an error.
fn resolve_topic<'a>(
    topics: &'a [Topic],
    topic_arg: Option<&str>,
    project_root: &Path,
) -> Result<&'a Topic> {
    match topic_arg {
        Some(pattern) => {
            resolve_topic_pattern(topics, pattern).map_err(|e| map_topic_match_error(e).into())
        }
        None => {
            let inferred = Repository::open(project_root)
                .ok()
                .and_then(|repo| topic_slug_from_head(&repo));
            let Some(slug) = inferred else {
                return Err(UmbodError::InvalidArgument(
                    "cannot infer topic: HEAD is not on a `topic/<slug>` branch; pass -t/--topic explicitly"
                        .to_owned(),
                )
                .into());
            };
            topics.iter().find(|t| t.slug == slug).ok_or_else(|| {
                UmbodError::NotFound(format!(
                    "HEAD is on `topic/{slug}` but no topic `{slug}` exists under __threads__/"
                ))
                .into()
            })
        }
    }
}

/// Map a [`TopicMatchError`] to a [`UmbodError`] for `umbod ask`'s `-t`
/// pattern resolution path.
fn map_topic_match_error(err: TopicMatchError) -> UmbodError {
    match err {
        TopicMatchError::NoMatch(pattern) => {
            UmbodError::NotFound(format!("no topic matches `{pattern}`"))
        }
        TopicMatchError::Ambiguous { pattern, candidates } => UmbodError::InvalidArgument(format!(
            "`{pattern}` matches {candidates:?} — ambiguous, use an exact slug"
        )),
    }
}

/// Create mode: mint a new question via [`append_question`].
fn run_create(req: &AskRequest<'_>, topic: &Topic, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // INDEX: clap's `required_unless_present_any = ["revise", "withdraw"]`
    // on `Command::Ask::text` guarantees `Some` here — `run_create` is
    // only reached when neither flag is set.
    let text = req
        .text
        .expect("clap guarantees TEXT is present in create mode");

    // Pre-cycle ask is legitimate (the LLM may file an `errands`-shaped
    // question before begin-cycle ever runs); a missing `cycles/` dir
    // surfaces as `Ok(None)` from `latest_cycle`, which we map to
    // "omit the `asked:` line".
    let asked_cycle = latest_cycle(topic)
        .with_context(|| format!("failed to read cycles for topic `{}`", topic.slug))?;

    // EXPLICIT: absent an explicit override, a newly minted question
    // defaults to soft — the new behaviour from R01-amendment
    // "umbod-ask softening"; `--hard`/`--priority hard` opt back into
    // the legacy blocking semantic for genuinely cycle-blocking
    // questions.
    let priority = req.priority.unwrap_or(QuestionPriority::Soft);

    let new_id = append_question(&topic.questions_path, text, asked_cycle, priority).with_context(
        || format!("failed to append question to QUESTIONS.md for topic `{}`", topic.slug),
    )?;

    let output = AskOutput {
        q_id: new_id,
        topic: topic.slug.clone(),
        priority: priority.label(),
    };

    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string(&output).context("failed to serialize ask output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("ask topic {slug}", slug = output.topic);
        let details_human = format!("{q_id} ({prio}) appended", q_id = output.q_id, prio = output.priority);
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "ask",
                topic: Some(&output.topic),
                verb_object: &verb_object,
                details_human: &details_human,
                details_json: serde_json::Value::Null,
                mode,
                color,
                transition: None,
                details_cap: None,
            }),
        );
    }
    Ok(())
}

/// Revise/withdraw mode: apply a [`Mutation`] via [`apply_mutation`].
fn run_mutation(req: &AskRequest<'_>, topic: &Topic, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // INDEX: clap's `requires = "id"` on both `--revise` and
    // `--withdraw` guarantees `Some` here.
    let id = req
        .id
        .expect("clap guarantees -i is present in revise/withdraw mode");

    // `Mutation::Revise` is refused by `apply_mutation` itself on a
    // non-open question (`QuestionsError::NotOpen`); `Mutation::Dismiss`
    // is not (see module docs), so withdraw needs its own gate here.
    if req.withdraw {
        require_open(&topic.questions_path, id, "--withdraw")?;
    }

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let cycle = latest_cycle(topic)
        .with_context(|| format!("failed to read cycles for topic `{}`", topic.slug))?;
    let ctx = MutationContext { today: &today, cycle };

    let (mode_label, mutation): (&'static str, Mutation) = if req.revise {
        (
            "revise",
            Mutation::Revise {
                prompt: req.text.map(str::to_owned),
                priority: req.priority,
            },
        )
    } else {
        (
            "withdraw",
            Mutation::Dismiss {
                reason: req.text.map(str::to_owned),
                actor: DismissActor::Agent,
            },
        )
    };

    let outcome: MutationOutcome = apply_mutation(&topic.questions_path, id, mutation, ctx)
        .map_err(|e| map_questions_error(&topic.slug, e))?;

    let output = AskMutationOutput {
        q_id: outcome.id.clone(),
        topic: topic.slug.clone(),
        mode: mode_label,
        from: outcome.from.to_string(),
        to: outcome.to.to_string(),
        detail: outcome.detail.clone(),
    };

    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string(&output).context("failed to serialize ask output as JSON")?;
        println!("{s}");
    } else {
        // Human/LLM only — `AskMutationOutput`'s `--json` shape above is
        // untouched (ask.rs owns its own JSON strategy; see module docs
        // on why it does not unify with `answer`'s `OkEnvelope`). The
        // transition rides through `mutation_summary_parts` so `revise`
        // reports `open → open`/`open → dismissed` etc. and `withdraw`
        // reports `open → dismissed`, composed with the existing prose
        // (`"dismissed by agent: <reason>"`, `"revised: prompt,
        // priority"`) instead of that prose replacing it. `details_cap`
        // caps the human-mode composition only — a revised prompt can
        // run arbitrarily long (user content), same rationale as
        // `answer`'s `--clear` (v0.8.1 patch), while a `withdraw`'s
        // auto-filled reason is bounded system text that must render
        // whole; `--json`/`--format llm` are untouched
        // (`AskMutationOutput.detail`/the LLM branch carry
        // `outcome.detail` in full). The `120` cap itself is a
        // call-site argument, not a shared constant — see the
        // `// EXPLICIT:` note below.
        let verb_object = format!(
            "{mode_label} question {q_id} in topic {slug}",
            mode_label = output.mode,
            q_id = output.q_id,
            slug = output.topic,
        );
        let parts = mutation_summary_parts(&outcome);
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "ask",
                topic: Some(&output.topic),
                verb_object: &verb_object,
                details_human: &parts.detail,
                details_json: parts.details_json,
                mode,
                color,
                transition: Some((&parts.from, &parts.to)),
                // EXPLICIT: 120, not `HumanRenderer::DEFAULT_MAX_COL_WIDTH`
                // (60) — same call-site argument as `answer`'s
                // equivalent summary (`src/commands/pi/answer.rs`): a
                // one-line mutation summary has no neighbouring table
                // columns to protect, so it can afford a wider detail
                // budget than a table cell. Two numbers drive 120:
                //   - `answer --clear`'s fixed prefix `"cleared
                //     dismissal; revealed existing answer: "` is 45
                //     chars, motivating a cap wide enough to identify
                //     the (unbounded, user-authored) revealed answer.
                //   - `default_dismiss_reason`'s `withdraw` case
                //     (questions.rs) is BOUNDED system-generated text:
                //     worst case "dismissed by agent: Question was
                //     withdrawn by the agent on <date>. Last cycle
                //     prior to withdrawal was: cycle-NNNN" = 117
                //     chars. The cap exists to bound unbounded user
                //     content, never to clip fixed-format system text
                //     — truncating it is pure information loss with
                //     no legibility gain. 120 clears 117 with
                //     headroom, so every auto-filled withdraw reason
                //     renders whole, while a long revised prompt or
                //     dismissal reason still truncates. Passed as an
                //     argument here (owner directive: no new
                //     module-level/global constant for this).
                details_cap: Some(120),
            }),
        );
    }
    Ok(())
}

/// Refuse `--withdraw` on a question that is not currently open.
///
/// [`apply_mutation`]'s `Mutation::Dismiss` branch does not itself gate
/// on status — a PI dismissing an already-answered, stale question is a
/// legitimate use of the same mutation — but the agent-facing
/// `--withdraw` mode is scoped to OPEN questions only: an agent
/// withdraws its own still-open question, it does not override a
/// settled record. This performs one extra parse (the file is
/// re-parsed again inside `apply_mutation`) so the open-only policy
/// stays visible at the CLI layer instead of being baked as an
/// actor-conditional branch into the shared mutation engine.
///
/// Canonicalizes `q_id` via [`canonicalize_q_id`] (`Q-1` resolves to the
/// section stored as `Q-001`), the same EXACT/CANONICAL axis
/// `apply_mutation` uses internally. An id that matches no question is
/// NOT an error here — it falls through so `apply_mutation` raises the
/// canonical `QuestionNotFound`, keeping exactly one error path for
/// "unknown id".
fn require_open(path: &Path, q_id: &str, flag: &str) -> Result<()> {
    let questions = parse_questions(path)
        .with_context(|| format!("failed to parse QUESTIONS.md at `{}`", path.display()))?;

    let canonical_id: String = canonicalize_q_id(q_id);

    if let Some(target) = questions.iter().find(|q| q.id == canonical_id) {
        if !target.is_open() {
            return Err(UmbodError::Refused(format!(
                "{canonical_id} is not open (current status: {}); {flag} only applies to open questions",
                target.status(),
            ))
            .into());
        }
    }
    Ok(())
}
