//! View models and document builders for `umbod questions`.
//!
//! Split from `commands::shared::questions` so the handler module (data
//! gathering + dispatch) and the rendering module (view models +
//! `Document` builders) are separate reviewable units.
//!
//! ## Render dispatch
//!
//! - **No read filter** (bare `umbod questions`) → **digest** — per-topic
//!   grouping, latest `next_decision` from `HANDOFF.md`, stall reminder,
//!   open-only questions.
//! - **Any read filter set** (`-t`/`-i`/`--status`/`--show`) → **flat
//!   table** — one row per question with `topic | Q-ID | prompt | asked
//!   | answer | status`, narrowed by [`ShowMode`].
//! - **`--full`** → **cards** — one full-prompt reading card per row
//!   (human output only; `--json`/`--format llm` are unaffected). Like
//!   the table, cards are narrowed by [`ShowMode`]: `--show question`
//!   keeps the prompt paragraph and drops the answer/dismissal
//!   sections, `--show answer` drops the prompt paragraph and keeps
//!   the answer section (or its placeholder) plus, when the row is
//!   dismissed, the dismissal section — the dismissal tombstone
//!   travels with the answer half.

use serde::Serialize;

use crate::state::TopicState;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;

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
    /// `derive_display_state` in `commands::shared::questions`).
    /// `Blocked` is no longer written by any code path, so this field —
    /// not the raw persisted state — is the one PI-facing consumers
    /// should read for the blocked cue.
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
/// priority, answer, status, dismissed_reason, dismissed_date,
/// dismissed_by}` so the JSON contract is byte-stable. The three
/// `dismissed_*` fields are `null` unless [`Self::status`] is
/// `"dismissed"`.
#[derive(Debug, Clone, Serialize)]
pub struct TableRowView {
    /// Topic slug.
    pub topic: String,
    /// Topic display state (kebab-case string): the persisted FSM state
    /// with a derived `"blocked"` overlay applied per
    /// `derive_display_state` — see [`DigestRowView::state`] for why.
    pub topic_state: String,
    /// Question ID (e.g. `"Q-001"`).
    pub id: String,
    /// Full question prompt.
    pub prompt: String,
    /// Cycle in which the question was asked, `null` when absent.
    pub asked_cycle: Option<u32>,
    /// Priority label — `"hard"` or `"soft"`.
    pub priority: String,
    /// Answer text, `null` when open (regardless of dismissal — a
    /// dismissal never clears a prior answer).
    pub answer: Option<String>,
    /// 3-way status label — `"open"` / `"answered"` / `"dismissed"`,
    /// minted via [`crate::questions::QuestionStatus::label`].
    pub status: String,
    /// Dismissal reason text, `null` unless dismissed.
    pub dismissed_reason: Option<String>,
    /// Dismissal date (`YYYY-MM-DD`), `null` unless dismissed AND the
    /// tombstone's signature suffix parsed.
    pub dismissed_date: Option<String>,
    /// Dismissal actor label (`"PI"` / `"agent"`), `null` unless
    /// dismissed AND the tombstone's signature suffix parsed to a
    /// recognised actor.
    pub dismissed_by: Option<String>,
}

/// Render axis for the human presentation: which half of the
/// question/answer pair to show. Never a row filter — see the
/// module-level doc. Applies uniformly to both human shapes: the TABLE
/// ([`table_to_document`]'s per-column gating) and the CARDS
/// ([`fullread_to_document`]'s per-section gating, `--full`).
// EXHAUSTIVE: pair/question/answer is the closed 3-way render axis
// fixed by the leaf spec; a fourth mode would be a deliberate UX change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowMode {
    /// Show both the question and the answer (default).
    Pair,
    /// Show only the question.
    Question,
    /// Show only the answer.
    Answer,
}

impl ShowMode {
    /// `true` iff the question/prompt half should render.
    #[must_use]
    const fn shows_question(self) -> bool {
        !matches!(self, Self::Answer)
    }

    /// `true` iff the answer half should render.
    #[must_use]
    const fn shows_answer(self) -> bool {
        !matches!(self, Self::Question)
    }
}

/// Render options bundle for the human (`--format human`) presentation
/// of a [`QuestionsView`].
///
/// Bundled into one struct — rather than threaded as separate
/// positional parameters — so a future render axis (a third field) only
/// touches this struct's definition and its one call site, not every
/// caller of [`QuestionsView::to_document`].
///
/// No longer `Copy`: [`Self::id_pattern_hint`] is an owned `String`
/// (behind an `Option`), and cloning a short CLI pattern on the rare
/// empty-result path is cheaper than fighting a borrow through
/// [`super::questions::render_view`]'s call chain for a struct built
/// once per invocation, not per row.
#[derive(Debug, Clone)]
pub struct RenderOpts {
    /// Which half of the question/answer pair to render (table AND
    /// cards; see [`ShowMode`]).
    pub show: ShowMode,
    /// `--full`: render one full-prompt card per row instead of the
    /// compact table. Moot for the DIGEST shape (only reachable without
    /// `--full`, see the handler's module doc).
    pub full: bool,
    /// The raw `-i/--id` pattern as typed, present only when the
    /// handler has ALREADY confirmed (via
    /// [`crate::matcher::padded_id_hint`], against the real question
    /// corpus) that zero-padding it would land on a question that is
    /// actually present. `None` whenever no such hint applies — no `-i`
    /// filter was set, the filter matched normally, or padding would
    /// not have helped — so the empty-result banner in
    /// [`table_to_document`]/[`fullread_to_document`] only ever computes
    /// [`crate::matcher::canonicalize_q_id`] on a pattern already known
    /// to resolve to a real id, never re-deriving or guessing the
    /// existence check itself.
    pub id_pattern_hint: Option<String>,
}

/// Typed view of a `umbod questions` read result — either a per-topic
/// digest or a flat filtered table.
///
/// This is the single source of truth for all read output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`QuestionsView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`QuestionsView::to_llm_document`] → [`LlmRenderer`].
///   That method takes no axis parameters, which is what makes
///   `--format llm` output invariant to `--show`/`--full` — there is no
///   parameter through which either could reach it.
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
    /// Table: filtered `umbod questions -t/-i/--status/--show`.
    Table {
        /// Per-question table rows.
        rows: Vec<TableRowView>,
    },
}

impl QuestionsView {
    /// Derive the presentation [`Document`] for the human renderer. The
    /// JSON shape is never altered here — only the view data is
    /// re-expressed as semantic blocks. This is the single Human entry
    /// point: it selects digest, table, or cards internally rather than
    /// leaving that choice to the caller.
    ///
    /// `opts.show` narrows which half of the question/answer pair the
    /// TABLE ([`table_to_document`]) and CARDS ([`fullread_to_document`])
    /// shapes render; the DIGEST shape ignores it — the digest is only
    /// reachable with no filter active, so `--show` is moot there.
    /// `opts.full` selects cards over the compact table; a DIGEST +
    /// `full` combination is currently unreachable from the CLI (the
    /// handler excludes `--full` from digest eligibility), but renders
    /// an empty cards view rather than panicking, matching the
    /// pre-existing graceful fallback.
    #[must_use]
    pub fn to_document(&self, opts: RenderOpts) -> Document {
        let hint = opts.id_pattern_hint.as_deref();
        match self {
            QuestionsView::Digest { .. } if opts.full => fullread_to_document(&[], opts.show, hint),
            QuestionsView::Digest { rows } => digest_to_document(rows),
            QuestionsView::Table { rows } if opts.full => {
                fullread_to_document(rows, opts.show, hint)
            }
            QuestionsView::Table { rows } => table_to_document(rows, opts.show, hint),
        }
    }

    /// Derive the presentation [`Document`] for the LLM (`--format
    /// llm`) renderer.
    ///
    /// Takes no axis parameters: this is the enforcement mechanism for
    /// the `--format llm` invariant to `--show`/`--full`, rather than a
    /// call-site convention that could drift. Always the DIGEST or
    /// TABLE shape at [`ShowMode::Pair`] — cards are a human-only
    /// presentation and never reach the LLM renderer.
    #[must_use]
    pub fn to_llm_document(&self) -> Document {
        // `id_pattern_hint` is always `None` here: the hint is a
        // human-composition affordance (see [`RenderOpts::id_pattern_hint`]),
        // and this method takes no axis parameters at all — the same
        // enforcement mechanism that keeps `--format llm` invariant to
        // `--show`/`--full` above.
        match self {
            QuestionsView::Digest { rows } => digest_to_document(rows),
            QuestionsView::Table { rows } => table_to_document(rows, ShowMode::Pair, None),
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

/// Compose the empty-result banner text shared by [`table_to_document`]
/// and [`fullread_to_document`], so the two human shapes never drift on
/// wording.
///
/// `id_pattern_hint` is `Some(pattern)` only when the handler has
/// already confirmed the hint is non-lying (see
/// [`RenderOpts::id_pattern_hint`]); this function then re-derives the
/// padded form via [`crate::matcher::canonicalize_q_id`] purely for
/// display — the existence check itself is never repeated here.
fn empty_filter_banner(id_pattern_hint: Option<&str>) -> String {
    let Some(pattern) = id_pattern_hint else {
        return "(no questions match the filter)".to_owned();
    };
    let padded = crate::matcher::canonicalize_q_id(pattern);
    format!(
        "(no questions match the filter — did you mean {padded}? bare -i {pattern} is a \
         prefix over zero-padded ids, so it selects the {pattern}xx range)"
    )
}

/// Build a [`Document`] for the flat table view.
///
/// `show` gates which of the prompt/answer columns are present —
/// [`ShowMode::Pair`] (default) keeps both, [`ShowMode::Question`] drops
/// the answer column, [`ShowMode::Answer`] drops the prompt column. The
/// `status` column (3-way: open/answered/dismissed) always renders via
/// [`Field::Outcome`] — printed verbatim, uncoloured, never borrowing
/// [`Field::State`]'s `TopicState` colouring (a dismissed *question* is
/// not a topic state). This is a RENDER filter only: row selection
/// happens upstream in the handler, never here — an empty `rows` slice
/// still means "no questions match the filter", not "hidden by
/// `--show`".
///
/// `id_pattern_hint` only affects the empty-result banner (see
/// [`empty_filter_banner`]) — it never changes row selection.
fn table_to_document(rows: &[TableRowView], show: ShowMode, id_pattern_hint: Option<&str>) -> Document {
    let mut doc = Document::new(None);

    if rows.is_empty() {
        doc.push(Block::Empty(empty_filter_banner(id_pattern_hint)));
        return doc;
    }

    let mut headers = vec!["topic".to_owned(), "id".to_owned()];
    if show.shows_question() {
        headers.push("prompt".to_owned());
    }
    headers.push("asked".to_owned());
    if show.shows_answer() {
        headers.push("answer".to_owned());
    }
    headers.push("status".to_owned());

    let table_rows: Vec<Vec<Field>> = rows
        .iter()
        .map(|r| {
            let mut cells = vec![
                // Topic slug as a plain field; state colouring is provided
                // by the section accent in the digest view. The table keeps
                // topic slugs as neutral identifiers per the output canon.
                Field::Plain(r.topic.clone()),
                Field::Id(r.id.clone()),
            ];
            if show.shows_question() {
                // Soft questions get a `[soft] ` marker on the prompt so
                // the PI can distinguish steering questions from blocking
                // ones at a glance. Hard is the default and prints
                // unmarked.
                let prompt_text = if r.priority == "soft" {
                    format!("[soft] {}", r.prompt)
                } else {
                    r.prompt.clone()
                };
                cells.push(Field::Plain(prompt_text));
            }
            let asked_str = r
                .asked_cycle
                .map_or_else(|| "-".to_owned(), |n| n.to_string());
            cells.push(Field::Plain(asked_str));
            if show.shows_answer() {
                let answer_str = r
                    .answer
                    .as_deref()
                    .unwrap_or("(no answer registered)")
                    .to_owned();
                cells.push(Field::Plain(answer_str));
            }
            // Status column: verbatim uncoloured label via Field::Outcome
            // — NOT Field::State(TopicState), which would render a
            // *topic* state colour where this is a *question* status.
            cells.push(Field::Outcome(r.status.clone()));
            cells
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
/// `show` gates which half of the card renders, with the same
/// per-half semantics as [`table_to_document`]: [`ShowMode::Question`]
/// keeps the id title + `topic`/`asked`/`status` KeyValues + prompt
/// paragraph and drops the answer section and the dismissal section;
/// [`ShowMode::Answer`] drops the prompt paragraph and keeps the answer
/// section (or the `(no answer registered)` placeholder) plus, when the
/// row is dismissed, the dismissal section — the dismissal tombstone
/// travels with the answer half since it describes how the question was
/// resolved, not what was asked. [`ShowMode::Pair`] (default) keeps
/// every section, matching the pre-`--show`-aware behaviour. The
/// `topic`/`asked`/`status` KeyValues and the id title stay unconditional
/// in all three modes — the title keeps the row identifiable even when
/// the prompt itself is hidden under `--show answer`.
///
/// The accent field drives the human renderer's gutter colour, one hue
/// per 3-way status: open reuses [`TopicState::NeedsPiReview`] (yellow /
/// `c.attention` — an "awaiting you" hue), answered reuses
/// [`TopicState::Paused`] (grey / `c.dormant` — a "settled" hue), and
/// dismissed reuses [`TopicState::PiReviewed`] (cyan) — the PI's own
/// closing gesture on a topic review, repurposed here as the PI's
/// closing gesture on a question. All three are members of the canon's
/// closed colour-role set; no new colour role is introduced.
///
/// `id_pattern_hint` only affects the empty-result banner (see
/// [`empty_filter_banner`]), identically to [`table_to_document`] — the
/// cards path and the table path must never disagree on whether (or
/// how) the hint is worded.
fn fullread_to_document(
    rows: &[TableRowView],
    show: ShowMode,
    id_pattern_hint: Option<&str>,
) -> Document {
    let mut doc = Document::new(Some("Questions".to_owned()));

    if rows.is_empty() {
        doc.push(Block::Empty(empty_filter_banner(id_pattern_hint)));
        return doc;
    }

    for row in rows {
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

        // topic/asked/status stay unconditional — `--show`-invariant per
        // the leaf spec, same as the table's identifying columns.
        let mut blocks = vec![Block::KeyValues(vec![
            ("topic".to_owned(), Field::Plain(row.topic.clone())),
            ("asked".to_owned(), Field::Plain(asked_str)),
            ("status".to_owned(), Field::Outcome(row.status.clone())),
        ])];

        if show.shows_question() {
            blocks.push(Block::Paragraph(row.prompt.clone()));
        }

        if show.shows_answer() {
            // Answer body, with the muted placeholder standing in for an
            // empty answer.
            let answer_text = row
                .answer
                .clone()
                .unwrap_or_else(|| "(no answer registered)".to_owned());
            blocks.push(Block::Section {
                title: "answer".to_owned(),
                blocks: vec![Block::Paragraph(answer_text)],
                accent: None,
            });

            // Dismissal reason travels with the answer half — nested
            // section, only present when dismissed.
            if row.status == "dismissed" {
                if let Some(reason) = &row.dismissed_reason {
                    blocks.push(Block::Section {
                        title: "dismissed".to_owned(),
                        blocks: vec![Block::Paragraph(reason.clone())],
                        accent: None,
                    });
                }
            }
        }

        // Accent carries the sole hue: attention (yellow) for open,
        // dormant (grey) for answered, pi-reviewed (cyan) for dismissed.
        let accent_state = match row.status.as_str() {
            "dismissed" => TopicState::PiReviewed,
            "answered" => TopicState::Paused,
            _ => TopicState::NeedsPiReview,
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

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod unit {
    use super::*;
    use crate::state::TopicState;
    use crate::ux::color::ColorConfig;
    use crate::ux::render::doc::Block;
    use crate::ux::render::llm::LlmRenderer;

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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty digest must produce an Empty block");
    }

    // -----------------------------------------------------------------------
    // QuestionsView::to_document — table shape
    // -----------------------------------------------------------------------

    fn make_table_row(prompt: &str, priority: &str, status: &str) -> TableRowView {
        TableRowView {
            topic: "alpha".to_owned(),
            topic_state: "active".to_owned(),
            id: "Q-001".to_owned(),
            prompt: prompt.to_owned(),
            asked_cycle: Some(1),
            priority: priority.to_owned(),
            answer: if status == "answered" {
                Some("answer text".to_owned())
            } else {
                None
            },
            status: status.to_owned(),
            dismissed_reason: if status == "dismissed" {
                Some("moot".to_owned())
            } else {
                None
            },
            dismissed_date: if status == "dismissed" {
                Some("2026-01-01".to_owned())
            } else {
                None
            },
            dismissed_by: if status == "dismissed" {
                Some("PI".to_owned())
            } else {
                None
            },
        }
    }

    fn make_table_view(prompt: &str, priority: &str) -> QuestionsView {
        QuestionsView::Table {
            rows: vec![make_table_row(prompt, priority, "open")],
        }
    }

    #[test]
    fn table_to_document_has_table_block() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let has_table = doc.blocks.iter().any(|b| matches!(b, Block::Table { .. }));
        assert!(has_table, "table view must produce a Table block");
    }

    #[test]
    fn table_to_document_headers_include_topic_id_prompt_asked_answer_status() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        if let Some(Block::Table { headers, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) {
            for col in &["topic", "id", "prompt", "asked", "answer", "status"] {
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        if let Some(Block::Table { rows, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) {
            // The prompt cell contains the [soft] tag.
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty table must produce an Empty block");
    }

    #[test]
    fn table_to_document_show_question_drops_answer_column() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Question,
            full: false,
            id_pattern_hint: None,
        });
        let Some(Block::Table { headers, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) else {
            panic!("Table block expected");
        };
        assert!(headers.iter().any(|h| h == "prompt"), "prompt column must stay: {headers:?}");
        assert!(!headers.iter().any(|h| h == "answer"), "answer column must be dropped: {headers:?}");
    }

    #[test]
    fn table_to_document_show_answer_drops_prompt_column() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Answer,
            full: false,
            id_pattern_hint: None,
        });
        let Some(Block::Table { headers, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) else {
            panic!("Table block expected");
        };
        assert!(!headers.iter().any(|h| h == "prompt"), "prompt column must be dropped: {headers:?}");
        assert!(headers.iter().any(|h| h == "answer"), "answer column must stay: {headers:?}");
    }

    #[test]
    fn table_to_document_show_answer_open_row_renders_placeholder() {
        let view = QuestionsView::Table {
            rows: vec![make_table_row("dtype budget?", "hard", "open")],
        };
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Answer,
            full: false,
            id_pattern_hint: None,
        });
        let Some(Block::Table { rows, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) else {
            panic!("Table block expected");
        };
        let has_placeholder = rows.iter().flatten().any(|f| {
            matches!(f, Field::Plain(s) if s == "(no answer registered)")
        });
        assert!(has_placeholder, "open row must render the placeholder under --show answer: {rows:?}");
    }

    #[test]
    fn table_to_document_status_column_uses_outcome_field() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let Some(Block::Table { rows, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) else {
            panic!("Table block expected");
        };
        let has_outcome = rows.iter().flatten().any(|f| matches!(f, Field::Outcome(s) if s == "open"));
        assert!(has_outcome, "status column must be a Field::Outcome(\"open\"): {rows:?}");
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
            answer: if status == "answered" || status == "dismissed" {
                Some("use float32".to_owned())
            } else {
                None
            },
            status: status.to_owned(),
            dismissed_reason: if status == "dismissed" {
                Some("superseded by Q-010".to_owned())
            } else {
                None
            },
            dismissed_date: if status == "dismissed" {
                Some("2026-02-02".to_owned())
            } else {
                None
            },
            dismissed_by: if status == "dismissed" {
                Some("PI".to_owned())
            } else {
                None
            },
        }
    }

    #[test]
    fn fullread_to_document_has_section_per_row() {
        let rows = vec![
            make_full_row("Q-001", "dtype budget?", "hard", "open"),
            make_full_row("Q-002", "batch size?", "hard", "answered"),
        ];
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
    fn fullread_to_document_open_answered_dismissed_accents_all_differ() {
        let open_row = make_full_row("Q-001", "dtype budget?", "hard", "open");
        let answered_row = make_full_row("Q-002", "batch size?", "hard", "answered");
        let dismissed_row = make_full_row("Q-003", "cell line?", "hard", "dismissed");
        let doc = fullread_to_document(&[open_row, answered_row, dismissed_row], ShowMode::Pair, None);
        let accents: Vec<Option<&Field>> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Section { accent, .. } => Some(accent.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(accents.len(), 3);
        assert_ne!(accents[0], accents[1], "open vs answered accents must differ");
        assert_ne!(accents[1], accents[2], "answered vs dismissed accents must differ");
        assert_ne!(accents[0], accents[2], "open vs dismissed accents must differ");
        assert_eq!(accents[2], Some(&Field::State(TopicState::PiReviewed)), "dismissed accent must be PiReviewed");
    }

    #[test]
    fn fullread_to_document_renders_answer_body_and_dismissal_reason() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "dismissed")];
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
        let Some(Block::Section { blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        let nested_titles: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Section { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert!(nested_titles.contains(&"answer"), "answer nested section missing: {nested_titles:?}");
        assert!(nested_titles.contains(&"dismissed"), "dismissed nested section missing: {nested_titles:?}");
    }

    #[test]
    fn fullread_to_document_show_question_drops_answer_and_dismissal_sections() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "dismissed")];
        let doc = fullread_to_document(&rows, ShowMode::Question, None);
        let Some(Block::Section { blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        let has_prompt = blocks
            .iter()
            .any(|b| matches!(b, Block::Paragraph(p) if p == "dtype budget?"));
        assert!(has_prompt, "prompt paragraph must stay under --show question: {blocks:?}");
        let nested_titles: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Section { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert!(nested_titles.is_empty(), "answer/dismissed sections must be dropped: {nested_titles:?}");
    }

    #[test]
    fn fullread_to_document_show_answer_drops_prompt_but_keeps_dismissal() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "dismissed")];
        let doc = fullread_to_document(&rows, ShowMode::Answer, None);
        let Some(Block::Section { blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        let has_prompt = blocks
            .iter()
            .any(|b| matches!(b, Block::Paragraph(p) if p == "dtype budget?"));
        assert!(!has_prompt, "prompt paragraph must be dropped under --show answer: {blocks:?}");
        let nested_titles: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Section { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert!(nested_titles.contains(&"answer"), "answer section must stay: {nested_titles:?}");
        assert!(
            nested_titles.contains(&"dismissed"),
            "dismissal tombstone must travel with the answer half: {nested_titles:?}",
        );
    }

    #[test]
    fn fullread_to_document_open_row_answer_section_shows_placeholder() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "open")];
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
        let Some(Block::Section { blocks, .. }) =
            doc.blocks.iter().find(|b| matches!(b, Block::Section { .. }))
        else {
            panic!("Section block expected");
        };
        let has_placeholder = blocks.iter().any(|b| match b {
            Block::Section { title, blocks: inner, .. } if title == "answer" => inner
                .iter()
                .any(|ib| matches!(ib, Block::Paragraph(p) if p == "(no answer registered)")),
            _ => false,
        });
        assert!(has_placeholder, "open row's answer section must show the placeholder: {blocks:?}");
    }

    #[test]
    fn fullread_to_document_empty_rows_yields_empty_block() {
        let doc = fullread_to_document(&[], ShowMode::Pair, None);
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty full view must produce an Empty block");
    }

    #[test]
    fn fullread_to_document_has_footer_count() {
        let rows = vec![make_full_row("Q-001", "dtype budget?", "hard", "open")];
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
        let doc = fullread_to_document(&rows, ShowMode::Pair, None);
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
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
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM digest must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_table_is_uncoloured() {
        let view = make_table_view("dtype?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM table must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_table_contains_question_data() {
        let view = make_table_view("dtype budget?", "hard");
        let doc = view.to_document(RenderOpts {
            show: ShowMode::Pair,
            full: false,
            id_pattern_hint: None,
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("dtype budget?"),
            "LLM table must contain question prompt; got: {out:?}",
        );
    }

    // -----------------------------------------------------------------------
    // JSON serialisation — schema is byte-stable
    // -----------------------------------------------------------------------
    //
    // NOTE: the JSON path in the handler's `render_view` serialises the
    // inner `rows` Vec directly (a top-level array), not the
    // `QuestionsView` wrapper.  These tests mirror that behaviour.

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
        let rows = vec![make_table_row("prompt?", "hard", "open")];
        let raw = serde_json::to_string_pretty(&rows).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let arr = parsed.as_array().unwrap();
        let row = &arr[0];
        assert_eq!(row["topic"].as_str(), Some("alpha"));
        assert_eq!(row["id"].as_str(), Some("Q-001"));
        assert_eq!(row["status"].as_str(), Some("open"));
        assert!(row["answer"].is_null());
        assert!(row["dismissed_reason"].is_null());
    }

    #[test]
    fn json_table_schema_dismissed_row_carries_tombstone_fields() {
        let rows = vec![make_table_row("prompt?", "hard", "dismissed")];
        let raw = serde_json::to_string_pretty(&rows).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let row = &parsed.as_array().unwrap()[0];
        assert_eq!(row["status"].as_str(), Some("dismissed"));
        assert_eq!(row["dismissed_reason"].as_str(), Some("moot"));
        assert_eq!(row["dismissed_date"].as_str(), Some("2026-01-01"));
        assert_eq!(row["dismissed_by"].as_str(), Some("PI"));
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
