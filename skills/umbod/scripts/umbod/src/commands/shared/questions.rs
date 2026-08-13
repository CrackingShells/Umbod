//! `umbod questions [-t PATTERN] [-i PATTERN] [--status ...] [--show ...]` —
//! cross-topic question dashboard.
//!
//! Renders either the **digest** view (bare invocation, no read filter
//! set) or a flat **table** view (any read filter set). Read-only:
//! mutation lives in the `umbod answer` / `umbod ask` verbs, not here.
//!
//! ## Architecture
//!
//! This module is the handler: it enumerates topics, parses
//! `QUESTIONS.md`, applies the read filters, and dispatches to the
//! [`super::questions_view`] module's [`QuestionsView`] — the single
//! data source for the two read shapes:
//! - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
//! - `--format human`: [`QuestionsView::to_document`] → [`HumanRenderer`].
//! - `--format llm`: [`QuestionsView::to_llm_document`] → [`LlmRenderer`].
//!   That method takes no `--show`/`--full` parameters (see
//!   [`render_view`]), so `--format llm` output structurally cannot
//!   vary with either.
//!
//! ## Render dispatch
//!
//! - **No read filter** (`-t`/`-i`/`--status`/`--show` all unset, and
//!   `--full` not passed) → **digest** — per-topic grouping, latest
//!   `next_decision` from `HANDOFF.md`, stall reminder, open-only
//!   questions.
//! - **Any read filter set** → **flat table** — one row per question
//!   with `topic | Q-ID | prompt | asked-cycle | answer | status`.
//! - **`--full`** → **cards**, human output only, narrowed by `--show`
//!   the same way the table is (see [`super::questions_view`]'s module
//!   doc for the per-half breakdown).
//!
//! ## Filter resolution (table mode)
//!
//! - **`-t/--topic PATTERN`**: permissive READ match via
//!   [`crate::matcher::topic_pattern_matches`] — every topic whose slug
//!   matches shows up (unlike `umbod answer`'s stricter
//!   `resolve_topic_pattern`, which must land on exactly one topic).
//! - **`-i/--id PATTERN`**: permissive READ match via
//!   [`crate::matcher::id_pattern_matches`] against each question's
//!   canonical zero-padded id.
//! - **`--status open,answered,dismissed|all`**: comma-separated and/or
//!   repeatable; `all` expands to all three. Default (no `--status`
//!   passed) is `open` — but the *emptiness* of the raw CLI vec is what
//!   the handler uses to decide digest-vs-table dispatch, not the
//!   resolved default, so a bare invocation still renders the digest.
//! - **`--show pair|question|answer`**: a RENDER filter, resolved in
//!   [`super::questions_view::ShowMode`] — see that module for why it
//!   never drops rows.
//!
//! ## Rendering modes
//!
//! - **Human (default)**: coloured topic headers (digest) or a
//!   fixed-width table (filtered). Empty result yields a one-line
//!   banner.
//! - **JSON (`--json`)**: digest → top-level array of per-topic objects;
//!   table → array of per-question objects (see
//!   [`super::questions_view::TableRowView`]). Both pretty-printed and
//!   invariant to `--show`/`--full`.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::commands::shared::questions_view::{
    DigestRowView, QuestionsView, RenderOpts, ShowMode, TableRowView,
};
use crate::cli::OutputMode;
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::matcher::{id_pattern_matches, topic_pattern_matches};
use crate::questions::{parse_questions, Question, QuestionPriority, QuestionStatus};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// Collapsed read-side argument bundle
// ---------------------------------------------------------------------------

/// Collapsed argument bundle for `umbod questions` read-side filtering.
///
/// `status` and `show` are deliberately left in their "unset" shape
/// (empty `Vec` / `None`) rather than pre-resolved to their defaults —
/// [`run_questions_to`] uses that emptiness as the digest-vs-table
/// dispatch signal (mirroring the old `all`/`open`/`answered` booleans'
/// role), then resolves the actual default (`{Open}` / [`ShowMode::Pair`])
/// only when building the table.
#[derive(Debug, Clone, Default)]
pub struct QuestionsReadArgs {
    /// `-t/--topic` pattern (matched via [`topic_pattern_matches`]),
    /// `None` when unset.
    pub topic_pattern: Option<String>,
    /// `-i/--id` pattern (matched via [`id_pattern_matches`]), `None`
    /// when unset.
    pub id_pattern: Option<String>,
    /// Resolved status set from `--status` (with `all` already expanded
    /// to all three variants); EMPTY means "unset" — resolved to
    /// `{Open}` when the filter is actually applied.
    pub status: Vec<QuestionStatus>,
    /// `--show` render axis; `None` means unset — resolved to
    /// [`ShowMode::Pair`] when rendering.
    pub show: Option<ShowMode>,
    /// `--full` cards view (human output only).
    pub full: bool,
}

impl QuestionsReadArgs {
    /// `true` iff any read filter is active — the "flat table, not
    /// digest" trigger. `--full` is deliberately excluded: it selects a
    /// presentation of the table rows, not a filter of its own (mirrors
    /// the pre-existing digest-mode exclusion for `--full`).
    fn any_filter(&self) -> bool {
        self.topic_pattern.is_some()
            || self.id_pattern.is_some()
            || !self.status.is_empty()
            || self.show.is_some()
    }

    /// Resolve the effective status set applied as a row filter:
    /// `{Open}` when `--status` was never passed, else the (already
    /// `all`-expanded) set the caller supplied.
    fn effective_status(&self) -> Vec<QuestionStatus> {
        if self.status.is_empty() {
            vec![QuestionStatus::Open]
        } else {
            self.status.clone()
        }
    }

    /// Resolve the effective show mode: [`ShowMode::Pair`] when
    /// `--show` was never passed.
    fn effective_show(&self) -> ShowMode {
        self.show.unwrap_or(ShowMode::Pair)
    }
}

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

/// Convert an internal [`Row`] to the serialisable [`TableRowView`].
fn row_to_view(row: &Row) -> TableRowView {
    // `priority` is always populated (legacy questions resolve
    // to "hard" via the parser default) so consumers can rely
    // on the field being present in every row.
    let priority_label = match row.question.priority {
        QuestionPriority::Hard => "hard",
        QuestionPriority::Soft => "soft",
    };
    let status = row.question.status();
    let (dismissed_reason, dismissed_date, dismissed_by) = match &row.question.dismissed {
        Some(d) => (
            Some(d.body.clone()),
            d.date.clone(),
            d.actor.map(|a| a.label().to_owned()),
        ),
        None => (None, None, None),
    };
    TableRowView {
        topic: row.slug.clone(),
        topic_state: format!("{}", row.state),
        id: row.question.id.clone(),
        prompt: row.question.prompt.clone(),
        asked_cycle: row.question.asked_cycle,
        priority: priority_label.to_owned(),
        answer: row.question.answer.clone(),
        status: status.label().to_owned(),
        dismissed_reason,
        dismissed_date,
        dismissed_by,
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
/// `umbod questions` is read-only: mutation lives in the `umbod answer`
/// / `umbod ask` verbs, not here.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or any
/// `QUESTIONS.md` fails strict parsing.
pub fn run_questions(
    project_root: &Path,
    args: &QuestionsReadArgs,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_questions_to(project_root, args, mode, color, &mut stdout)
}

/// Same as [`run_questions`] but writes into the supplied writer.
///
/// ## Read-mode dispatch
///
/// When no read filter is active ([`QuestionsReadArgs::any_filter`] is
/// `false`) and `--full` was not passed, the function renders the
/// **digest** (per-topic grouping, `next_decision`, stall reminder,
/// open-only questions). Otherwise it renders the flat **table** with
/// the supplied filters applied.
///
/// # Errors
///
/// See [`run_questions`]. Additionally returns I/O errors from `out`.
pub fn run_questions_to<W: std::io::Write>(
    project_root: &Path,
    args: &QuestionsReadArgs,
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
    // though it carries no pattern/status/show filter of its own.
    let digest_mode = !args.any_filter() && !args.full;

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
        render_view(
            &view,
            mode,
            RenderOpts {
                show: args.effective_show(),
                full: args.full,
                // Digest mode is only reachable with no read filter
                // active at all (see `digest_mode` above), so there is
                // no `-i` pattern to hint about here.
                id_pattern_hint: None,
            },
            color,
            out,
        )?;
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
    // Every id + status pair that survives the `-t/--topic` filter,
    // ignoring `-i/--id` entirely — the candidate pool `id_pattern_hint`
    // below checks the *padded* pattern against, so the hint can never
    // name an id that the topic/status filters would have excluded
    // anyway (which would make it a lie).
    let mut ids_ignoring_id_filter: Vec<(String, QuestionStatus)> = Vec::new();
    for topic in &topics {
        if let Some(pattern) = &args.topic_pattern {
            if !topic_pattern_matches(&topic.slug, pattern) {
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
            ids_ignoring_id_filter.push((q.id.clone(), q.status()));
            if let Some(pattern) = &args.id_pattern {
                if !id_pattern_matches(&q.id, pattern) {
                    continue;
                }
            }
            rows.push(build_row(topic, q, display_state));
        }
    }

    // EXPLICIT: `--status` selects the 3-way status set; the default
    // (no `--status` passed) keeps only open questions. `all` is
    // already expanded to the full 3-element set by the CLI-to-args
    // conversion, so this is a plain set-membership test.
    let effective_status = args.effective_status();
    let filtered: Vec<Row> = rows
        .into_iter()
        .filter(|r| effective_status.contains(&r.question.status()))
        .collect();

    // Only computed when the table came back empty AND an `-i` pattern
    // was actually set — see [`RenderOpts::id_pattern_hint`]. The
    // candidate pool is status-filtered too (by the same `effective_status`
    // the table rows themselves were filtered by), so the hint is only
    // ever raised for an id that would ACTUALLY show up in this exact
    // view if the caller had typed the padded form instead.
    let id_pattern_hint = if filtered.is_empty() {
        args.id_pattern.as_deref().and_then(|pattern| {
            let candidates = ids_ignoring_id_filter
                .iter()
                .filter(|(_, status)| effective_status.contains(status))
                .map(|(id, _)| id.as_str());
            crate::matcher::padded_id_hint(pattern, candidates).map(|_padded_id| pattern.to_owned())
        })
    } else {
        None
    };

    let table_rows: Vec<TableRowView> = filtered.iter().map(row_to_view).collect();
    let view = QuestionsView::Table { rows: table_rows };
    render_view(
        &view,
        mode,
        RenderOpts {
            show: args.effective_show(),
            full: args.full,
            id_pattern_hint,
        },
        color,
        out,
    )?;
    Ok(())
}

/// Dispatch a [`QuestionsView`] to the correct output mode.
///
/// JSON output serialises the inner `rows` Vec directly (a top-level
/// array) so the contract is byte-identical to the previous inline
/// `serde_json::json!` construction, and is invariant to both `full`
/// and `show`.
///
/// `opts` (`show` + `full`) is consulted ONLY in the `Human` arm, via
/// [`QuestionsView::to_document`]: `Json` always takes the same path
/// regardless of either field, and `Llm` calls
/// [`QuestionsView::to_llm_document`] — a method with no `show`/`full`
/// parameters at all — so neither `--full` nor `--show` can ever change
/// machine-readable output (HARD REQUIREMENT — see the `--show`/`--full`
/// parity tests in `tests/cmd_questions.rs`).
fn render_view<W: std::io::Write>(
    view: &QuestionsView,
    mode: OutputMode,
    opts: RenderOpts,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    match mode {
        OutputMode::Json => {
            // Emit the inner rows Vec as a top-level JSON array.
            // EXPLICIT: do NOT serialise `view` itself — the enum wrapper
            // would add a redundant `rows` key. The contract is a bare array.
            // `opts` is intentionally never read here.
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
        OutputMode::Human => {
            // Captured before `opts` moves into `to_document` below —
            // `RenderOpts` is no longer `Copy` now that it carries an
            // owned `id_pattern_hint: Option<String>` (see that field's
            // doc), so the `bool` needs pulling out first.
            let full = opts.full;
            // `to_document` selects digest / table / cards internally
            // from `opts.full`, and narrows table/cards by `opts.show`.
            let doc = view.to_document(opts);
            // Wrap width is a renderer concern: cards (`--full`) wrap at
            // the resolved terminal width, the compact table keeps the
            // renderer's built-in default.
            let renderer = if full {
                HumanRenderer::with_width(color, resolve_render_width())
            } else {
                HumanRenderer::new(color)
            };
            let rendered = renderer.render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            // No axis parameters — see this function's doc.
            let doc = view.to_llm_document();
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
