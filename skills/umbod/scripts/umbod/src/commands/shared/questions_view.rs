//! View models and document builders for `umbod questions`.
//!
//! Extracted from `commands::shared::questions` so the handler module
//! (data gathering + dispatch) and the rendering module (view models +
//! `Document` builders) are separate reviewable units. No behaviour
//! change relative to the pre-extraction module — this is a pure move.
//!
//! ## Render dispatch
//!
//! - **No read filter** (`--all`, `--topic`, `--open`, `--answered` all
//!   unset) → **digest** — per-topic grouping, latest `next_decision`
//!   from `HANDOFF.md`, stall reminder, open-only questions.
//! - **Any read filter set** → **flat table** — one row per question
//!   with `topic | Q-ID | prompt | asked-cycle | answer-snippet`.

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
/// priority, answer, status}` so the JSON contract is byte-stable.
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
