//! `umbod questions [--all | --topic X] [--open | --answered]` —
//! cross-topic question dashboard.
//!
//! Renders either the **digest** view (bare invocation, no read filter
//! set) or a flat **table** view (any read filter set).
//!
//! ## Architecture
//!
//! One [`QuestionsView`] is the single data source for the two read shapes:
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

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::shared::map_questions_error;
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::git_ops::assert_head_on_working_branch;
use crate::questions::{parse_questions, set_answer, AnswerMode, Question, QuestionPriority};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// Serialisable view model (READ paths only)
// ---------------------------------------------------------------------------

/// JSON-serialisable question row inside a digest topic entry.
///
/// Field names and order reproduce the previous `json!` payload for the
/// `open_questions` array inside each digest row, so the JSON contract
/// is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct DigestQuestionView {
    /// Question ID (e.g. `"Q-001"`).
    pub id: String,
    /// Full question prompt.
    pub prompt: String,
    /// Cycle in which the question was asked, `null` when absent.
    pub asked_cycle: Option<u32>,
    /// Priority label — `"hard"` or `"soft"`.
    pub priority: String,
}

/// JSON-serialisable row for the digest view (one entry per topic).
///
/// Field names match `{topic, state, next_decision, latest_cycle,
/// open_questions, stall_message}` so the JSON contract is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct DigestRowView {
    /// Topic slug.
    pub topic: String,
    /// Display state (kebab-case string e.g. `"active"`): the persisted
    /// FSM state with a derived `"blocked"` overlay applied when the
    /// topic has at least one open hard question (see
    /// [`derive_display_state`]). `Blocked` is no longer written by any
    /// code path, so this field — not the raw persisted state — is the
    /// one PI-facing consumers should read for the blocked cue.
    pub state: String,
    /// Latest HANDOFF.next_decision text, or `null` when the topic
    /// has not finished a cycle.
    pub next_decision: Option<String>,
    /// Latest cycle number, `null` when no cycles exist.
    pub latest_cycle: Option<u32>,
    /// Open questions for the topic, in parser order.
    pub open_questions: Vec<DigestQuestionView>,
    /// Stalled-topic reminder text, `null` when not stalled.
    pub stall_message: Option<String>,
}

/// JSON-serialisable row for the flat table view (one entry per question).
///
/// Field names match `{topic, topic_state, id, prompt, asked_cycle,
/// priority, answer, status}` so the JSON contract is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct TableRowView {
    /// Topic slug.
    pub topic: String,
    /// Topic display state (kebab-case string): the persisted FSM state
    /// with a derived `"blocked"` overlay applied per
    /// [`derive_display_state`] — see [`DigestRowView::state`] for why.
    pub topic_state: String,
    /// Question ID (e.g. `"Q-001"`).
    pub id: String,
    /// Full question prompt.
    pub prompt: String,
    /// Cycle in which the question was asked, `null` when absent.
    pub asked_cycle: Option<u32>,
    /// Priority label — `"hard"` or `"soft"`.
    pub priority: String,
    /// Answer text, `null` when open.
    pub answer: Option<String>,
    /// Status label — `"open"` or `"answered"`.
    pub status: String,
}

/// Typed view of a `umbod questions` read result — either a per-topic
/// digest or a flat filtered table.
///
/// This is the single source of truth for all three read output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`QuestionsView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`QuestionsView::to_document`] → [`LlmRenderer`].
// EXHAUSTIVE: two shapes are the stable contract; a new shape (e.g.
// "calendar" view) is a deliberate UX addition, not a forward-compat hook.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum QuestionsView {
    /// Digest: bare `umbod questions`, no filters.
    Digest {
        /// Per-topic digest rows.
        rows: Vec<DigestRowView>,
    },
    /// Table: filtered `umbod questions --topic X` etc.
    Table {
        /// Per-question table rows.
        rows: Vec<TableRowView>,
    },
}

impl QuestionsView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        match self {
            QuestionsView::Digest { rows } => digest_to_document(rows),
            QuestionsView::Table { rows } => table_to_document(rows),
        }
    }
}

// ---------------------------------------------------------------------------
// Document builders
// ---------------------------------------------------------------------------

/// Build a [`Document`] for the digest view.
fn digest_to_document(rows: &[DigestRowView]) -> Document {
    let mut doc = Document::new(None);

    if rows.is_empty() {
        doc.push(Block::Empty("(no topics under __threads__/)".to_owned()));
        return doc;
    }

    for row in rows {
        let state_typed = parse_state(&row.state);

        // Section per topic: title carries the slug and state in brackets
        // (preserving the legacy "# alpha [active]" format); the section
        // accent hues the gutter bar with the state colour.
        let section_title = format!("{} [{}]", row.topic, row.state);
        let mut section_blocks: Vec<Block> = Vec::new();

        // Stall callout (Bad severity) when stalled.
        if let Some(msg) = &row.stall_message {
            section_blocks.push(Block::Callout {
                severity: crate::ux::render::doc::Severity::Bad,
                text: msg.clone(),
            });
        }

        // next_decision as a KeyValues row.
        let nd_text = row
            .next_decision
            .as_deref()
            .unwrap_or("(no cycle yet)")
            .to_owned();
        section_blocks.push(Block::KeyValues(vec![
            ("state".to_owned(), Field::State(state_typed)),
            ("next".to_owned(), Field::Plain(nd_text)),
        ]));

        // Open questions list.
        if row.open_questions.is_empty() {
            section_blocks.push(Block::Empty("open questions: (none)".to_owned()));
        } else {
            let items: Vec<String> = row
                .open_questions
                .iter()
                .map(|q| {
                    // Soft questions get a `[soft]` marker so the PI can
                    // tell at a glance which questions gate the cycle
                    // (hard, unmarked) and which are steering-only.
                    let tag = if q.priority == "soft" { " [soft]" } else { "" };
                    format!("{} {}{tag}", q.id, q.prompt)
                })
                .collect();
            section_blocks.push(Block::Section {
                title: format!("open questions ({})", row.open_questions.len()),
                blocks: vec![Block::List {
                    ordered: false,
                    items,
                }],
                accent: None,
            });
        }

        // latest_cycle line.
        if let Some(n) = row.latest_cycle {
            section_blocks.push(Block::KeyValues(vec![(
                "latest cycle".to_owned(),
                Field::Plain(format!("cycle-{n:03}")),
            )]));
        }

        doc.push(Block::Section {
            title: section_title,
            blocks: section_blocks,
            accent: Some(Field::State(state_typed)),
        });
    }

    doc
}

/// Build a [`Document`] for the flat table view.
fn table_to_document(rows: &[TableRowView]) -> Document {
    let mut doc = Document::new(None);

    if rows.is_empty() {
        doc.push(Block::Empty(
            "(no questions match the filter)".to_owned(),
        ));
        return doc;
    }

    // Table: topic / id / prompt / asked / answer
    let headers = vec![
        "topic".to_owned(),
        "id".to_owned(),
        "prompt".to_owned(),
        "asked".to_owned(),
        "answer".to_owned(),
    ];

    let table_rows: Vec<Vec<Field>> = rows
        .iter()
        .map(|r| {
            // Soft questions get a `[soft] ` marker on the prompt
            // so the PI can distinguish steering questions from blocking
            // ones at a glance. Hard is the default and prints unmarked.
            let prompt_text = if r.priority == "soft" {
                format!("[soft] {}", r.prompt)
            } else {
                r.prompt.clone()
            };
            let asked_str = r
                .asked_cycle
                .map_or_else(|| "-".to_owned(), |n| n.to_string());
            let answer_str = r.answer.as_deref().unwrap_or("(open)").to_owned();
            vec![
                // Topic slug as a plain field; state colouring is provided
                // by the section accent in the digest view. The table keeps
                // topic slugs as neutral identifiers per the output canon.
                Field::Plain(r.topic.clone()),
                Field::Id(r.id.clone()),
                Field::Plain(prompt_text),
                Field::Plain(asked_str),
                Field::Plain(answer_str),
            ]
        })
        .collect();

    doc.push(Block::Table {
        headers,
        rows: table_rows,
        // Prompt text is free-form and often runs long; cap it so the
        // table stays terminal-legible instead of widening to the
        // longest prompt in the topic.
        max_col_width: Some(HumanRenderer::DEFAULT_MAX_COL_WIDTH),
    });

    // Footer count.
    let n = rows.len();
    let s = if n == 1 { "" } else { "s" };
    doc.push(Block::Paragraph(format!("({n} question{s})")));

    doc
}

/// Build a [`Document`] for the `--full` cards reading view.
///
/// Renders one [`Block::Section`] per row — the daily read→answer view.
/// Unlike [`table_to_document`], the prompt is never truncated and the
/// `[soft]` marker (when present) moves from the prompt text to the
/// section title, so the paragraph body stays the clean prompt string.
///
/// The accent field drives the human renderer's gutter colour: open
/// questions reuse [`TopicState::NeedsPiReview`] (yellow / `c.attention`
/// — an "awaiting you" hue) and answered questions reuse
/// [`TopicState::Paused`] (grey / `c.dormant` — a "settled" hue). Both
/// are members of the canon's closed colour-role set; no new colour role
/// is introduced.
#[must_use]
pub fn fullread_to_document(rows: &[TableRowView]) -> Document {
    let mut doc = Document::new(Some("Questions".to_owned()));

    if rows.is_empty() {
        doc.push(Block::Empty(
            "(no questions match the filter)".to_owned(),
        ));
        return doc;
    }

    for row in rows {
        let is_open = row.status == "open";

        // Soft questions get a `[soft]` marker in the TITLE (not the
        // prompt body) so the prompt paragraph stays the clean text.
        let title = if row.priority == "soft" {
            format!("{} [soft]", row.id)
        } else {
            row.id.clone()
        };

        let asked_str = row
            .asked_cycle
            .map_or_else(|| "-".to_owned(), |n| format!("cycle {n}"));
        let status_str = if is_open { "open" } else { "answered" }.to_owned();

        let mut blocks = vec![Block::KeyValues(vec![
            ("topic".to_owned(), Field::Plain(row.topic.clone())),
            ("asked".to_owned(), Field::Plain(asked_str)),
            ("status".to_owned(), Field::Plain(status_str)),
        ])];
        blocks.push(Block::Paragraph(row.prompt.clone()));

        // Accent carries the sole hue: attention (yellow) for open,
        // dormant (grey) for answered. Title and KeyValues stay
        // uncoloured per the canon's selective-reading rule.
        let accent_state = if is_open {
            TopicState::NeedsPiReview
        } else {
            TopicState::Paused
        };

        doc.push(Block::Section {
            title,
            blocks,
            accent: Some(Field::State(accent_state)),
        });
    }

    // Footer count — same shape as the table path's footer.
    let n = rows.len();
    let s = if n == 1 { "" } else { "s" };
    doc.push(Block::Paragraph(format!("({n} question{s})")));

    doc
}

/// Parse a kebab-case state string back to a typed [`TopicState`].
///
/// Falls back to `TopicState::Active` for unknown strings so the renderer
/// never panics on unexpected data.
fn parse_state(s: &str) -> TopicState {
    serde_json::from_value::<TopicState>(serde_json::Value::String(s.to_owned()))
        .unwrap_or(TopicState::Active)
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
/// When `answer.is_some()` the write branch is taken (see
/// [`run_questions_to`] for details).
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
    id: Option<&str>,
    answer: Option<&str>,
    overwrite: bool,
    append: bool,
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
        id,
        answer,
        overwrite,
        append,
        mode,
        color,
        &mut stdout,
    )
}

/// Same as [`run_questions`] but writes into the supplied writer.
///
/// ## Write-mode dispatch
///
/// When `answer.is_some()` the write branch is taken first (before
/// any read rendering): validates the id shape, checks the main-branch
/// gate, resolves the topic, maps `(overwrite, append)` to an
/// [`crate::questions::AnswerMode`], calls
/// [`crate::questions::set_answer`], and emits a success summary.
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
    id: Option<&str>,
    answer: Option<&str>,
    overwrite: bool,
    append: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {

    // -----------------------------------------------------------------------
    // Write mode: --answer present → answer the question in place BEFORE
    // any read rendering.
    // -----------------------------------------------------------------------
    if let Some(answer_text) = answer {
        // Both --topic and --id are required by clap when --answer is
        // set, so these unwraps are guaranteed by the CLI layer.
        let topic_slug = topic_filter.expect("--topic required with --answer (clap enforces)");
        let q_id = id.expect("--id required with --answer (clap enforces)");

        // Validate --id shape: must match Q-NNN (Q- prefix + digits).
        let id_valid = q_id.strip_prefix("Q-").is_some_and(|rest| {
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        });
        if !id_valid {
            return Err(anyhow!(UmbodError::InvalidArgument(format!(
                "invalid question id '{q_id}': expected Q-NNN"
            ))));
        }

        // Reject empty --answer text.
        if answer_text.trim().is_empty() {
            return Err(anyhow!(UmbodError::InvalidArgument(
                "--answer text must not be empty".to_owned()
            )));
        }

        // Branch-alignment gate: PI signaling lands on main.
        let repo = Repository::open(project_root).with_context(|| {
            format!("failed to open git repo at `{}`", project_root.display())
        })?;
        assert_head_on_working_branch(&repo)?;

        // Resolve the topic via enumerate_topics.
        let topics = enumerate_topics(project_root).with_context(|| {
            format!(
                "failed to enumerate topics under `{}`",
                project_root.display()
            )
        })?;
        let resolved = topics.iter().find(|t| t.slug == topic_slug).ok_or_else(|| {
            anyhow!(UmbodError::NotFound(format!(
                "topic '{topic_slug}' not found under __threads__/"
            )))
        })?;

        // Determine AnswerMode from flags + question state.
        // If the file is empty/absent and the id doesn't exist,
        // QuestionNotFound is surfaced by set_answer; fall through.
        let answer_mode = if overwrite {
            AnswerMode::Overwrite
        } else if append {
            AnswerMode::Append
        } else {
            // FillOpen: set_answer will refuse if already answered.
            AnswerMode::FillOpen
        };

        let today = Utc::now().format("%Y-%m-%d").to_string();

        set_answer(
            &resolved.questions_path,
            q_id,
            answer_text,
            answer_mode,
            &today,
        )
        .map_err(|e| anyhow!(map_questions_error(topic_slug, e)))?;

        let verb_object = format!("questions topic {topic_slug} {q_id}");
        let details_human = format!("{q_id} answered (open → answered)");
        let details_json = serde_json::json!({
            "topic": topic_slug,
            "id": q_id,
            "transition": "open → answered",
            "path": resolved.questions_path.display().to_string(),
        });
        writeln!(
            out,
            "{}",
            render_summary(SummaryArgs {
                command: "questions",
                topic: Some(topic_slug),
                verb_object: &verb_object,
                details_human: &details_human,
                details_json,
                mode,
                color,
                transition: None,
            }),
        )?;
        return Ok(());
    }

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

    let status_filter = resolve_status_filter(open, answered);
    let filtered: Vec<Row> = rows
        .into_iter()
        .filter(|r| status_filter.matches(r))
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

// ---------------------------------------------------------------------------
// Status filter
// ---------------------------------------------------------------------------

/// Resolved status filter. The clap layer guarantees `open` and
/// `answered` cannot both be true.
// EXHAUSTIVE: three possible filter buckets exist by construction
// (open-only / answered-only / both — i.e. no status restriction).
// Adding a fourth (e.g. "stale: open for > N cycles") is a
// protocol-visible addition, not a forward-compat hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFilter {
    /// Default — open questions only.
    OpenOnly,
    /// `--answered` — answered questions only.
    AnsweredOnly,
    /// Both `--open` and `--answered` (currently rejected by clap, but
    /// the variant exists so a future "no filter" mode can be wired
    /// without churn).
    Both,
}

impl StatusFilter {
    /// Does this filter accept `row`?
    const fn matches(self, row: &Row) -> bool {
        match self {
            Self::OpenOnly => row.question.answer.is_none(),
            Self::AnsweredOnly => row.question.answer.is_some(),
            Self::Both => true,
        }
    }
}

/// Apply the leaf's "default = open" rule.
const fn resolve_status_filter(open: bool, answered: bool) -> StatusFilter {
    match (open, answered) {
        // EXPLICIT: `(true, true)` cannot occur because clap declares
        // `--open` and `--answered` mutually exclusive. We still cover
        // it so the match is exhaustive without an `_` arm — keeping
        // future flag additions visible at compile time.
        (true, true) => StatusFilter::Both,
        (false, true) => StatusFilter::AnsweredOnly,
        // Default branch: neither flag, or `--open`. Both are "open only".
        (true, false) | (false, false) => StatusFilter::OpenOnly,
    }
}


// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod unit {
    use super::*;
    use crate::state::TopicState;
    use crate::ux::color::ColorConfig;
    use crate::ux::render::doc::Block;

    #[test]
    fn resolve_status_filter_default_is_open_only() {
        assert_eq!(resolve_status_filter(false, false), StatusFilter::OpenOnly);
    }

    #[test]
    fn resolve_status_filter_open_alone_is_open_only() {
        assert_eq!(resolve_status_filter(true, false), StatusFilter::OpenOnly);
    }

    #[test]
    fn resolve_status_filter_answered_alone_is_answered_only() {
        assert_eq!(resolve_status_filter(false, true), StatusFilter::AnsweredOnly);
    }

    // -----------------------------------------------------------------------
    // QuestionsView::to_document — digest shape
    // -----------------------------------------------------------------------

    fn make_digest_view(topic: &str, state: &str, qs: Vec<DigestQuestionView>) -> QuestionsView {
        QuestionsView::Digest {
            rows: vec![DigestRowView {
                topic: topic.to_owned(),
                state: state.to_owned(),
                next_decision: Some("address dtype budget".to_owned()),
                latest_cycle: Some(1),
                open_questions: qs,
                stall_message: None,
            }],
        }
    }

    #[test]
    fn digest_to_document_has_section_per_topic() {
        let view = make_digest_view("alpha", "active", vec![]);
        let doc = view.to_document();
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert!(section_count >= 1, "must have at least one section");
    }

    #[test]
    fn digest_to_document_soft_question_gets_tag() {
        let view = make_digest_view(
            "alpha",
            "active",
            vec![DigestQuestionView {
                id: "Q-001".to_owned(),
                prompt: "is the sky blue?".to_owned(),
                asked_cycle: Some(1),
                priority: "soft".to_owned(),
            }],
        );
        let doc = view.to_document();
        // Find any list item that contains Q-001
        fn find_in_blocks(blocks: &[Block]) -> bool {
            for b in blocks {
                match b {
                    Block::List { items, .. } => {
                        if items.iter().any(|i| i.contains("[soft]")) {
                            return true;
                        }
                    }
                    Block::Section { blocks: inner, .. } => {
                        if find_in_blocks(inner) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        assert!(
            find_in_blocks(&doc.blocks),
            "soft question must have [soft] tag in document",
        );
    }

    #[test]
    fn digest_to_document_empty_topics_yields_empty_block() {
        let view = QuestionsView::Digest { rows: vec![] };
        let doc = view.to_document();
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty digest must produce an Empty block");
    }

    // -----------------------------------------------------------------------
    // QuestionsView::to_document — table shape
    // -----------------------------------------------------------------------

    fn make_table_view(prompt: &str, priority: &str) -> QuestionsView {
        QuestionsView::Table {
            rows: vec![TableRowView {
                topic: "alpha".to_owned(),
                topic_state: "active".to_owned(),
                id: "Q-001".to_owned(),
                prompt: prompt.to_owned(),
                asked_cycle: Some(1),
                priority: priority.to_owned(),
                answer: None,
                status: "open".to_owned(),
            }],
        }
    }

    #[test]
    fn table_to_document_has_table_block() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document();
        let has_table = doc.blocks.iter().any(|b| matches!(b, Block::Table { .. }));
        assert!(has_table, "table view must produce a Table block");
    }

    #[test]
    fn table_to_document_headers_include_topic_id_prompt_asked_answer() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document();
        if let Some(Block::Table { headers, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) {
            for col in &["topic", "id", "prompt", "asked", "answer"] {
                assert!(
                    headers.iter().any(|h| h == col),
                    "headers must contain `{col}`; got: {headers:?}",
                );
            }
        } else {
            panic!("Table block expected");
        }
    }

    #[test]
    fn table_to_document_soft_question_prompt_has_tag() {
        let view = make_table_view("dtype budget?", "soft");
        let doc = view.to_document();
        if let Some(Block::Table { rows, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) {
            // The prompt cell (index 2) contains the [soft] tag.
            let has_soft_tag = rows.iter().flatten().any(|f| {
                matches!(f, Field::Plain(s) | Field::Id(s) if s.contains("[soft]"))
            });
            assert!(has_soft_tag, "soft question must have [soft] tag in table prompt cell");
        } else {
            panic!("Table block expected");
        }
    }

    #[test]
    fn table_to_document_empty_rows_yields_empty_block() {
        let view = QuestionsView::Table { rows: vec![] };
        let doc = view.to_document();
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty table must produce an Empty block");
    }

    // -----------------------------------------------------------------------
    // fullread_to_document — cards view (`--full`)
    // -----------------------------------------------------------------------

    fn make_full_row(id: &str, prompt: &str, priority: &str, status: &str) -> TableRowView {
        TableRowView {
            topic: "alpha".to_owned(),
            topic_state: "active".to_owned(),
            id: id.to_owned(),
            prompt: prompt.to_owned(),
            asked_cycle: Some(3),
            priority: priority.to_owned(),
            answer: if status == "answered" {
                Some("use float32".to_owned())
            } else {
                None
            },
            status: status.to_owned(),
        }
    }

    #[test]
    fn fullread_to_document_has_section_per_row() {
        let rows = vec![
            make_full_row("Q-001", "dtype budget?", "hard", "open"),
            make_full_row("Q-002", "batch size?", "hard", "answered"),
        ];
        let doc = fullread_to_document(&rows);
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert_eq!(section_count, 2, "one section per row");
    }

    #[test]
    fn fullread_to_document_soft_marker_in_title_not_prompt() {
        let rows = vec![make_full_row("Q-001", "how many epochs?", "soft", "open")];
        let doc = fullread_to_document(&rows);
        let Some(Block::Section { title, blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        assert!(title.contains("[soft]"), "title must carry [soft] marker: {title:?}");
        let has_clean_prompt = blocks.iter().any(|b| {
            matches!(b, Block::Paragraph(p) if p == "how many epochs?" && !p.contains("[soft]"))
        });
        assert!(has_clean_prompt, "prompt paragraph must be clean (no [soft]): {blocks:?}");
    }

    #[test]
    fn fullread_to_document_keyvalues_has_topic_asked_status() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "open")];
        let doc = fullread_to_document(&rows);
        let Some(Block::Section { blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        let Some(Block::KeyValues(pairs)) = blocks.iter().find(|b| matches!(b, Block::KeyValues(_)))
        else {
            panic!("KeyValues block expected");
        };
        let keys: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        for k in ["topic", "asked", "status"] {
            assert!(keys.contains(&k), "KeyValues must include `{k}`; got: {keys:?}");
        }
    }

    #[test]
    fn fullread_to_document_open_and_answered_accents_differ() {
        let open_row = make_full_row("Q-001", "dtype budget?", "hard", "open");
        let answered_row = make_full_row("Q-002", "batch size?", "hard", "answered");
        let doc = fullread_to_document(&[open_row, answered_row]);
        let accents: Vec<Option<&Field>> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Section { accent, .. } => Some(accent.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(accents.len(), 2);
        assert_ne!(accents[0], accents[1], "open vs answered accents must differ");
    }

    #[test]
    fn fullread_to_document_empty_rows_yields_empty_block() {
        let doc = fullread_to_document(&[]);
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty full view must produce an Empty block");
    }

    #[test]
    fn fullread_to_document_has_footer_count() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "open")];
        let doc = fullread_to_document(&rows);
        let has_footer = doc
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Paragraph(p) if p == "(1 question)"));
        assert!(has_footer, "footer count paragraph missing: {:?}", doc.blocks);
    }

    #[test]
    fn fullread_human_render_wraps_full_prompt_and_has_gutter() {
        let long_prompt =
            "should we use float32 or bfloat16 for the training run given the memory budget constraints on the cluster";
        let rows = vec![make_full_row("Q-001", long_prompt, "hard", "open")];
        let doc = fullread_to_document(&rows);
        let out = HumanRenderer::with_width(&ColorConfig::disabled(), 60).render(&doc);

        assert!(out.contains("Q-001"), "question id must appear: {out}");
        assert!(out.contains("▏"), "gutter glyph must appear: {out}");

        // The full prompt text must be present but wrapped across
        // multiple lines (no single line holds the whole >60-char prompt).
        assert!(
            !out.lines().any(|l| l.contains(long_prompt)),
            "prompt must be wrapped, not on one line: {out}",
        );
        for word in long_prompt.split_whitespace() {
            assert!(out.contains(word), "word `{word}` missing after wrap: {out}");
        }

        // No decorative glyphs and no leaked [soft] marker inside the
        // prompt paragraph (hard question here, so no marker at all).
        assert!(!out.contains('\u{b7}'), "middle dot must not appear: {out}");
        assert!(!out.contains('\u{2026}'), "ellipsis must not appear: {out}");
        assert!(!out.contains("[soft] "), "prompt paragraph must not carry [soft] prefix: {out}");
        assert!(!out.contains("--answer"), "no inline answer-command hint: {out}");
    }

    #[test]
    fn fullread_llm_render_contains_full_prompt_text() {
        let long_prompt = "should we use float32 or bfloat16 given the memory budget";
        let rows = vec![make_full_row("Q-001", long_prompt, "hard", "open")];
        let doc = fullread_to_document(&rows);
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains(long_prompt), "LLM render must contain full prompt: {out}");
        assert!(!out.contains('\x1b'), "LLM render must be uncoloured: {out:?}");
    }

    // -----------------------------------------------------------------------
    // Human renderer — no retired glyph
    // -----------------------------------------------------------------------

    #[test]
    fn human_no_retired_glyph_digest() {
        let view = make_digest_view(
            "alpha",
            "active",
            vec![DigestQuestionView {
                id: "Q-001".to_owned(),
                prompt: "dtype?".to_owned(),
                asked_cycle: Some(1),
                priority: "hard".to_owned(),
            }],
        );
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
            assert!(
                !out.contains(g),
                "retired glyph `{g}` must not appear; got: {out:?}",
            );
        }
    }

    #[test]
    fn human_no_retired_glyph_table() {
        let view = make_table_view("dtype?", "hard");
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
            assert!(
                !out.contains(g),
                "retired glyph `{g}` must not appear; got: {out:?}",
            );
        }
    }

    // -----------------------------------------------------------------------
    // LLM renderer — terse + uncoloured
    // -----------------------------------------------------------------------

    #[test]
    fn llm_digest_is_uncoloured() {
        let view = make_digest_view("alpha", "active", vec![]);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM digest must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_table_is_uncoloured() {
        let view = make_table_view("dtype?", "hard");
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM table must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_table_contains_question_data() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("dtype budget?"),
            "LLM table must contain question prompt; got: {out:?}",
        );
    }

    // -----------------------------------------------------------------------
    // JSON serialisation — digest schema is byte-stable
    // -----------------------------------------------------------------------
    //
    // NOTE: the JSON path in `render_view` serialises the inner `rows` Vec
    // directly (a top-level array), not the `QuestionsView` wrapper.  These
    // tests mirror that behaviour.

    #[test]
    fn json_digest_schema_has_required_keys() {
        let rows = vec![DigestRowView {
            topic: "alpha".to_owned(),
            state: "active".to_owned(),
            next_decision: Some("decide".to_owned()),
            latest_cycle: Some(1),
            open_questions: vec![DigestQuestionView {
                id: "Q-001".to_owned(),
                prompt: "prompt?".to_owned(),
                asked_cycle: Some(1),
                priority: "hard".to_owned(),
            }],
            stall_message: None,
        }];
        let raw = serde_json::to_string_pretty(&rows).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let arr = parsed.as_array().unwrap();
        let row = &arr[0];
        assert_eq!(row["topic"].as_str(), Some("alpha"));
        assert_eq!(row["state"].as_str(), Some("active"));
        assert!(row["next_decision"].is_string());
        assert!(row["latest_cycle"].is_number());
        assert!(row["open_questions"].is_array());
        assert!(row["stall_message"].is_null());
    }

    #[test]
    fn json_table_schema_has_required_keys() {
        let rows = vec![TableRowView {
            topic: "alpha".to_owned(),
            topic_state: "active".to_owned(),
            id: "Q-001".to_owned(),
            prompt: "prompt?".to_owned(),
            asked_cycle: Some(1),
            priority: "hard".to_owned(),
            answer: None,
            status: "open".to_owned(),
        }];
        let raw = serde_json::to_string_pretty(&rows).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let arr = parsed.as_array().unwrap();
        let row = &arr[0];
        assert_eq!(row["topic"].as_str(), Some("alpha"));
        assert_eq!(row["id"].as_str(), Some("Q-001"));
        assert_eq!(row["status"].as_str(), Some("open"));
        assert!(row["answer"].is_null());
    }

    // -----------------------------------------------------------------------
    // `parse_state` round-trips known variants
    // -----------------------------------------------------------------------

    #[test]
    fn parse_state_round_trips_active() {
        assert_eq!(parse_state("active"), TopicState::Active);
    }

    #[test]
    fn parse_state_round_trips_blocked() {
        assert_eq!(parse_state("blocked"), TopicState::Blocked);
    }

    #[test]
    fn parse_state_unknown_falls_back_to_active() {
        assert_eq!(parse_state("unknown-xyz"), TopicState::Active);
    }
}
