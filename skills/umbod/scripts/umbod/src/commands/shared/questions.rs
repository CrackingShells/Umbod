//! `umbod questions [--all | --topic X] [--open | --answered]` —
//! cross-topic question dashboard.
//!
//! Renders either the **digest** view (bare invocation, no read filter
//! set) or a flat **table** view (any read filter set).
//!
//! ## Architecture
//!
//! This module is the handler: it enumerates topics, parses
//! `QUESTIONS.md`, applies the read filters, and dispatches to the
//! [`super::questions_view`] module's [`QuestionsView`] — the single
//! data source for the two read shapes:
//! - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
//! - `--format human`: [`QuestionsView::to_document`] → [`HumanRenderer`].
//! - `--format llm`: [`QuestionsView::to_document`] → [`LlmRenderer`].
//!
//! ## Render dispatch
//!
//! - **No read filter** (`--all`, `--topic`, `--open`, `--answered` all
//!   unset) → **digest** — per-topic grouping, latest `next_decision`
//!   from `HANDOFF.md`, stall reminder, open-only questions.
//! - **Any read filter set** → **flat table** — one row per question
//!   with `topic | Q-ID | prompt | asked-cycle | answer-snippet`.
//!
//! ## Filter resolution (table mode)
//!
//! - **Topic filter**: `--topic X` restricts to a single topic;
//!   `--all` lists every topic (the default in this implementation
//!   since there is no separate "current" notion at the CLI layer).
//!   The two flags are mutually exclusive at the clap layer.
//! - **Status filter**: `--open` keeps only questions whose `*answer:*`
//!   block is empty (i.e. [`Question::is_open`] returns `true`).
//!   `--answered` keeps only questions whose answer block is
//!   non-empty. Default (neither flag set) is `open` per the leaf spec.
//!   The two flags are mutually exclusive at the clap layer.
//!
//! ## Rendering modes
//!
//! - **Human (default)**: coloured topic headers (digest) or a
//!   fixed-width table (filtered). Empty result yields a one-line
//!   banner.
//! - **JSON (`--json`)**: digest → top-level array of per-topic objects
//!   `{topic, state, next_decision, latest_cycle, open_questions,
//!   stall_message}`; table → array of `{topic, id, prompt,
//!   asked_cycle, answer, status}` objects. Both pretty-printed.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::cli::OutputMode;
use crate::commands::shared::questions_view::{
    fullread_to_document, DigestRowView, QuestionsView, TableRowView,
};
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::questions::{parse_questions, Question, QuestionPriority};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// Data gathering — digest
// ---------------------------------------------------------------------------

/// Per-topic aggregate used internally during digest construction.
#[derive(Debug, Clone)]
struct DigestRow {
    /// Topic slug.
    slug: String,
    /// Display state — [`derive_display_state`] applied to the persisted
    /// FSM state, so `Blocked` is present here whenever the topic has an
    /// open hard question even though nothing wrote it to disk.
    state: TopicState,
    /// Latest HANDOFF.next_decision text, or `None` when the topic
    /// has not finished a cycle.
    next_decision: Option<String>,
    /// Latest cycle number for the HANDOFF / WORKLOG pointer.
    latest_cycle: Option<u32>,
    /// Open questions for the topic, in parser order.
    open_questions: Vec<Question>,
    /// Stalled-topic reminder text (only populated when the *persisted*
    /// state is `Stalled` — `stall_message` is deliberately keyed off the
    /// raw persisted state, not `state` above, since `Stalled` remains a
    /// real finish-cycle-owned persisted state untouched by the
    /// derived-blocked overlay).
    stall_message: Option<String>,
}

/// Build one [`DigestRow`] for `topic`.
fn build_digest_row(topic: &Topic) -> Result<DigestRow> {
    let questions = parse_questions(&topic.questions_path).with_context(|| {
        format!(
            "failed to parse QUESTIONS.md for topic `{}`",
            topic.slug,
        )
    })?;
    let open_hard_count = questions.iter().filter(|q| q.is_open_hard()).count();
    let open_questions: Vec<Question> = questions.into_iter().filter(Question::is_open).collect();
    let display_state = derive_display_state(topic.status.state, open_hard_count);

    let last_cycle_n = latest_cycle(topic).ok().flatten();
    let next_decision = last_cycle_n
        .and_then(|n| {
            let handoff = cycle_dir_path(topic, n).join("HANDOFF.md");
            validate_handoff(&handoff).ok()
        })
        .map(|fm: HandoffFrontmatter| fm.next_decision);

    let stall_message = if topic.status.state == TopicState::Stalled {
        let cycle_label = last_cycle_n.map_or("(no cycles)".to_owned(), |n| format!("cycle-{n:03}"));
        Some(format!(
            "STALLED — run `umbod resume {slug}` to acknowledge and reactivate. \
             Review open questions in QUESTIONS.md and the latest HANDOFF at {cycle_label}.",
            slug = topic.slug,
        ))
    } else {
        None
    };

    Ok(DigestRow {
        slug: topic.slug.clone(),
        state: display_state,
        next_decision,
        latest_cycle: last_cycle_n,
        open_questions,
        stall_message,
    })
}

/// Convert an internal [`DigestRow`] to the serialisable [`DigestRowView`].
fn digest_row_to_view(row: &DigestRow) -> DigestRowView {
    use crate::commands::shared::questions_view::DigestQuestionView;

    // EXHAUSTIVE: priority label covers all variants —
    // hard (unmarked, blocking) and soft (steering, non-blocking).
    // Adding a third variant is a deliberate protocol change, not a hook.
    let open_questions: Vec<DigestQuestionView> = row
        .open_questions
        .iter()
        .map(|q| {
            let priority_label = match q.priority {
                QuestionPriority::Hard => "hard",
                QuestionPriority::Soft => "soft",
            };
            DigestQuestionView {
                id: q.id.clone(),
                prompt: q.prompt.clone(),
                asked_cycle: q.asked_cycle,
                priority: priority_label.to_owned(),
            }
        })
        .collect();

    DigestRowView {
        topic: row.slug.clone(),
        state: format!("{}", row.state),
        next_decision: row.next_decision.clone(),
        latest_cycle: row.latest_cycle,
        open_questions,
        stall_message: row.stall_message.clone(),
    }
}

/// Derive the display state for a topic: overlay `Blocked` onto an
/// `Active` / `PiReviewed` persisted state when it carries at least one
/// open *hard* question.
///
/// `Blocked` is no longer a persisted STATUS state (nothing writes it
/// now that the wake-time auto-flip engine has been retired), so the
/// digest header and table `topic_state` field must recompute the
/// "blocked" cue at read time rather than trusting the raw persisted
/// state — otherwise a topic with an open hard question would silently
/// read as plain `active`. Mirrors
/// [`crate::selection::topic_eligibility`]: every other persisted state
/// (including a stale on-disk `Blocked` left over from before this
/// migration, or `needs-pi-review` / `paused` / `stalled` / `closed`)
/// passes through unchanged — only `Active` / `PiReviewed` topics can be
/// overlaid.
fn derive_display_state(persisted: TopicState, open_hard_count: usize) -> TopicState {
    if matches!(persisted, TopicState::Active | TopicState::PiReviewed) && open_hard_count > 0 {
        TopicState::Blocked
    } else {
        persisted
    }
}

// ---------------------------------------------------------------------------
// Data gathering — table
// ---------------------------------------------------------------------------

/// One row of the rendered dashboard (internal).
#[derive(Debug, Clone)]
struct Row {
    /// Topic slug.
    slug: String,
    /// Display state — [`derive_display_state`] applied to the topic's
    /// persisted FSM state (see [`DigestRow::state`] for the rationale).
    state: TopicState,
    /// The question to render.
    question: Question,
}

impl Row {
    /// `true` iff the underlying question is open.
    fn is_open(&self) -> bool {
        self.question.is_open()
    }
}

/// Convert an internal [`Row`] to the serialisable [`TableRowView`].
fn row_to_view(row: &Row) -> TableRowView {
    // `priority` is always populated (legacy questions resolve
    // to "hard" via the parser default) so consumers can rely
    // on the field being present in every row.
    let priority_label = match row.question.priority {
        QuestionPriority::Hard => "hard",
        QuestionPriority::Soft => "soft",
    };
    TableRowView {
        topic: row.slug.clone(),
        topic_state: format!("{}", row.state),
        id: row.question.id.clone(),
        prompt: row.question.prompt.clone(),
        asked_cycle: row.question.asked_cycle,
        priority: priority_label.to_owned(),
        answer: row.question.answer.clone(),
        status: if row.is_open() { "open" } else { "answered" }.to_owned(),
    }
}

/// Build a [`Row`] for `question` under `topic`, carrying `display_state`
/// — the topic's [`derive_display_state`]-derived state, computed once
/// per topic by the caller from that topic's full question list (not
/// re-derived per-question, since it depends on the *topic's* open hard
/// question count, not any single row's question).
fn build_row(topic: &Topic, question: Question, display_state: TopicState) -> Row {
    Row {
        slug: topic.slug.clone(),
        state: display_state,
        question,
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run `umbod questions` against `project_root`, writing to stdout.
///
/// `topic_filter` is `None` when `--all` is set or no `--topic` was
/// passed. `open` and `answered` are the raw flag values; the filter
/// is normalised inside per the rules in the module header. `full`
/// selects the `--full` cards reading view for human output only (see
/// [`render_view`]) — it never changes `--json` / `--format llm` output.
///
/// `umbod questions` is read-only: mutation lives in the `umbod answer`
/// / `umbod ask` verbs (a separate leaf), not here.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or any
/// `QUESTIONS.md` fails strict parsing.
#[allow(clippy::too_many_arguments)]
pub fn run_questions(
    project_root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    full: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_questions_to(
        project_root,
        all,
        topic_filter,
        open,
        answered,
        full,
        mode,
        color,
        &mut stdout,
    )
}

/// Same as [`run_questions`] but writes into the supplied writer.
///
/// ## Read-mode dispatch
///
/// When no read filter is active (`!all && topic_filter.is_none() &&
/// !open && !answered`) the function renders the **digest**
/// (per-topic grouping, `next_decision`, stall reminder, open-only
/// questions). Otherwise it renders the flat
/// **table** with the supplied filters applied.
///
/// # Errors
///
/// See [`run_questions`]. Additionally returns I/O errors from `out`.
#[allow(clippy::too_many_arguments)]
pub fn run_questions_to<W: std::io::Write>(
    project_root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    full: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    // EXPLICIT: when no read filter is set we render the digest view
    // (per-topic grouping + next_decision). Any filter → flat table.
    // This matches the "digest is the default" decision locked in the
    // approved plan (Part A, §Behavior). `--full` always resolves flat
    // rows (the cards view is a presentation of the table shape, not the
    // digest), so it is excluded from digest eligibility here even
    // though it carries no topic/open/answered filter of its own.
    let digest_mode = !all && topic_filter.is_none() && !open && !answered && !full;

    if digest_mode {
        let topics = enumerate_topics(project_root).with_context(|| {
            format!(
                "failed to enumerate topics under `{}`",
                project_root.display()
            )
        })?;
        let mut digest_rows: Vec<DigestRowView> = Vec::with_capacity(topics.len());
        for topic in &topics {
            let row = build_digest_row(topic)?;
            digest_rows.push(digest_row_to_view(&row));
        }

        let view = QuestionsView::Digest { rows: digest_rows };
        render_view(&view, mode, full, color, out)?;
        return Ok(());
    }

    // Table / filtered mode.
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;

    let mut rows: Vec<Row> = Vec::new();
    for topic in &topics {
        if let Some(slug) = topic_filter {
            if topic.slug != slug {
                continue;
            }
        }
        let qs = parse_questions(&topic.questions_path).with_context(|| {
            format!(
                "failed to parse QUESTIONS.md for topic `{}`",
                topic.slug,
            )
        })?;
        let open_hard_count = qs.iter().filter(|q| q.is_open_hard()).count();
        let display_state = derive_display_state(topic.status.state, open_hard_count);
        for q in qs {
            rows.push(build_row(topic, q, display_state));
        }
    }

    // EXPLICIT: `--answered` keeps only answered questions; the default
    // (neither flag, or `--open`) keeps only open ones. Clap declares
    // `--open` and `--answered` mutually exclusive, so `answered` alone
    // is enough to pick the branch.
    let filtered: Vec<Row> = rows
        .into_iter()
        .filter(|r| {
            if answered {
                r.question.answer.is_some()
            } else {
                r.question.answer.is_none()
            }
        })
        .collect();

    let table_rows: Vec<TableRowView> = filtered.iter().map(row_to_view).collect();
    let view = QuestionsView::Table { rows: table_rows };
    render_view(&view, mode, full, color, out)?;
    Ok(())
}

/// Dispatch a [`QuestionsView`] to the correct output mode.
///
/// JSON output serialises the inner `rows` Vec directly (a top-level
/// array) so the contract is byte-identical to the previous inline
/// `serde_json::json!` construction.
///
/// `full` selects the `--full` cards reading view. It is consulted ONLY
/// in the `Human` arm: `Json` and `Llm` always take the exact same path
/// regardless of `full`, so `--full` can never change machine-readable
/// output (HARD REQUIREMENT — see module tests `*_full_json_parity` /
/// `*_full_llm_parity` in `tests/cmd_questions.rs`).
fn render_view<W: std::io::Write>(
    view: &QuestionsView,
    mode: OutputMode,
    full: bool,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    match mode {
        OutputMode::Json => {
            // Emit the inner rows Vec as a top-level JSON array.
            // EXPLICIT: do NOT serialise `view` itself — the enum wrapper
            // would add a redundant `rows` key. The contract is a bare array.
            // `full` is intentionally never read here.
            let json = match view {
                QuestionsView::Digest { rows } => {
                    serde_json::to_string_pretty(rows).unwrap_or_else(|_| "[]".to_owned())
                }
                QuestionsView::Table { rows } => {
                    serde_json::to_string_pretty(rows).unwrap_or_else(|_| "[]".to_owned())
                }
            };
            writeln!(out, "{json}")?;
        }
        OutputMode::Human if full => {
            // Cards view: only reachable for QuestionsView::Table since
            // `digest_mode` excludes `full` upstream, but match on the
            // rows generically so a future digest+full combination would
            // still render something sane instead of panicking.
            let rows: &[TableRowView] = match view {
                QuestionsView::Table { rows } => rows,
                QuestionsView::Digest { .. } => &[],
            };
            let doc = fullread_to_document(rows);
            let width = resolve_render_width();
            let rendered = HumanRenderer::with_width(color, width).render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Human => {
            let doc = view.to_document();
            let rendered = HumanRenderer::new(color).render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            let doc = view.to_document();
            let rendered = LlmRenderer::new().render(&doc);
            write!(out, "{rendered}")?;
        }
    }
    Ok(())
}

/// Resolve the terminal width used to wrap `--full` cards.
///
/// Reads `COLUMNS` (set by most shells on resize; also settable directly
/// by tests/CI for deterministic wrapping), falling back to 80 when
/// unset or unparsable. Clamped to a minimum of 40 columns so a
/// misconfigured/tiny `COLUMNS` value cannot collapse the cards into an
/// unreadable single-word-per-line layout.
fn resolve_render_width() -> usize {
    const DEFAULT_WIDTH: usize = 80;
    const MIN_WIDTH: usize = 40;
    std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(DEFAULT_WIDTH)
        .max(MIN_WIDTH)
}
