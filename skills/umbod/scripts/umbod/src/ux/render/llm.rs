//! Terse, uncoloured LLM renderer for [`Document`] values.
//!
//! [`LlmRenderer`] renders the same [`Document`] model as
//! [`super::human::HumanRenderer`] but targets agent / LLM consumption:
//! flat `key: value` lines, stable section labels, no padding, no gutter,
//! no ANSI colour bytes. Terseness saves tokens and the deterministic
//! shape is machine-parseable.
//!
//! ## Output contract
//!
//! - Always uncoloured — no `\x1b` bytes.
//! - `KeyValues` → one `key: value` line per pair.
//! - `Table` → one line per row, cells as `col_header=value` joined by `; `;
//!   a `StatedId` cell is followed by `state=<kebab|none>`.
//! - `List` → `- item` one per line.
//! - `Callout` → `severity: text`.
//! - `Diff` → `+`/`-`/` ` prefixed lines verbatim.
//! - `Markdown` / `Paragraph` → verbatim trimmed.
//! - `Empty` → `(none)`.
//! - Gutter / accent ignored — no decoration.
//!
//! ## Design rationale
//!
//! The LLM face is a render of the **same** [`Document`] model, so it
//! cannot drift from the human or JSON face. Stability and terseness take
//! precedence over aesthetics.

use crate::state::{Priority, TopicState};
use crate::ux::render::doc::{Block, DiffLine, Document, Field, Severity};

/// Renders a [`Document`] to terse, deterministic, uncoloured text for
/// agent / LLM consumption.
///
/// `LlmRenderer` is stateless — construct one with [`LlmRenderer::new`]
/// or `LlmRenderer::default()` and call [`render`](LlmRenderer::render).
pub struct LlmRenderer;

impl LlmRenderer {
    /// Create a new `LlmRenderer`.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Render `doc` to flat, uncoloured text.
    ///
    /// The returned string ends with a single newline (unless `doc` is
    /// entirely empty). No ANSI escape bytes are ever emitted.
    #[must_use]
    pub fn render(&self, doc: &Document) -> String {
        let mut out = String::new();

        if let Some(title) = &doc.title {
            out.push_str("# ");
            out.push_str(title.trim());
            out.push('\n');
        }

        for block in &doc.blocks {
            self.render_block(block, &mut out);
        }

        out
    }

    // ------------------------------------------------------------------
    // Block dispatch
    // ------------------------------------------------------------------

    fn render_block(&self, block: &Block, out: &mut String) {
        match block {
            Block::Heading { text, .. } => {
                out.push_str(text.trim());
                out.push('\n');
            }
            Block::Section { title, blocks, .. } => {
                // Stable section label
                out.push_str("## ");
                out.push_str(title.trim());
                out.push('\n');
                for child in blocks {
                    self.render_block(child, out);
                }
            }
            Block::Paragraph(text) => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    out.push_str(trimmed);
                    out.push('\n');
                }
            }
            Block::KeyValues(pairs) => {
                for (key, value) in pairs {
                    out.push_str(key.trim());
                    out.push_str(": ");
                    out.push_str(&field_plain(value));
                    out.push('\n');
                }
            }
            // EXPLICIT: `max_col_width` is a human-face-only presentation
            // hint; the LLM renderer always emits full untruncated text.
            Block::Table { headers, rows, .. } => {
                for row in rows {
                    let pairs: Vec<String> = headers
                        .iter()
                        .enumerate()
                        .map(|(ci, h)| {
                            let cell = row.get(ci);
                            let val = cell.map_or_else(String::new, field_plain);
                            let mut pair = format!("{}={}", h.trim(), val);
                            // A state-coloured cell carries its state as a
                            // word, since the LLM face has no colour.
                            if let Some(Field::StatedId { state, .. }) = cell {
                                pair.push_str("; state=");
                                pair.push_str(state.map_or("none", state_label));
                            }
                            pair
                        })
                        .collect();
                    out.push_str(&pairs.join("; "));
                    out.push('\n');
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    out.push_str("- ");
                    out.push_str(item.trim());
                    out.push('\n');
                }
            }
            Block::Callout { severity, text } => {
                out.push_str(severity_label(*severity));
                out.push_str(": ");
                out.push_str(text.trim());
                out.push('\n');
            }
            Block::Diff { hunks } => {
                for hunk in hunks {
                    match hunk {
                        DiffLine::Added(s) => {
                            out.push('+');
                            out.push_str(s);
                            out.push('\n');
                        }
                        DiffLine::Removed(s) => {
                            out.push('-');
                            out.push_str(s);
                            out.push('\n');
                        }
                        DiffLine::Context(s) => {
                            out.push(' ');
                            out.push_str(s);
                            out.push('\n');
                        }
                    }
                }
            }
            Block::Markdown(src) => {
                // Verbatim trimmed — the LLM consumer understands Markdown.
                let trimmed = src.trim();
                if !trimmed.is_empty() {
                    out.push_str(trimmed);
                    out.push('\n');
                }
            }
            Block::Empty(_) => {
                out.push_str("(none)");
                out.push('\n');
            }
        }
    }
}

impl Default for LlmRenderer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Field helpers
// ---------------------------------------------------------------------------

/// Plain text representation of a [`Field`] for LLM output.
fn field_plain(field: &Field) -> String {
    match field {
        Field::State(s) => state_label(*s).to_owned(),
        Field::Priority(p) => priority_label(*p).to_owned(),
        Field::Count(n) => n.to_string(),
        Field::Id(s) | Field::Outcome(s) | Field::Plain(s) => s.trim().to_owned(),
        Field::StatedId { text, .. } => text.trim().to_owned(),
        Field::Path(p) => p.display().to_string(),
        // LLM renderer: emit plain text only — no colour wrapping.
        Field::Severity { text, .. } => text.trim().to_owned(),
    }
}

/// Lower-case kebab label for [`TopicState`].
const fn state_label(state: TopicState) -> &'static str {
    match state {
        TopicState::Active => "active",
        TopicState::NeedsPiReview => "needs-pi-review",
        TopicState::PiReviewed => "pi-reviewed",
        TopicState::Blocked => "blocked",
        TopicState::Stalled => "stalled",
        TopicState::Paused => "paused",
        TopicState::Closed => "closed",
    }
}

/// Lower-case label for [`Priority`].
const fn priority_label(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}

/// Lower-case label for [`Severity`] (used in callout lines).
const fn severity_label(sev: Severity) -> &'static str {
    match sev {
        Severity::Info => "info",
        Severity::Ok => "ok",
        Severity::Warn => "warn",
        Severity::Bad => "error",
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Priority, TopicState};
    use crate::ux::render::doc::{Block, DiffLine, Document, Field, Severity};
    use std::path::PathBuf;

    // ------------------------------------------------------------------
    // Flat key:value output
    // ------------------------------------------------------------------

    #[test]
    fn key_values_flat_one_per_line() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![
            ("state".to_owned(), Field::State(TopicState::Active)),
            ("count".to_owned(), Field::Count(3)),
        ]));
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("state: active"), "state must be flat key:value");
        assert!(out.contains("count: 3"));
    }

    #[test]
    fn output_has_no_ansi_escapes() {
        let mut doc = Document::new(Some("Topic".to_owned()));
        doc.accent = Some(Field::State(TopicState::Active));
        doc.push(Block::KeyValues(vec![
            ("state".to_owned(), Field::State(TopicState::Active)),
            (
                "path".to_owned(),
                Field::Path(PathBuf::from("/work/topic")),
            ),
        ]));
        doc.push(Block::Table {
            headers: vec!["topic".to_owned(), "state".to_owned()],
            rows: vec![vec![
                Field::Id("alpha".to_owned()),
                Field::State(TopicState::Active),
            ]],
            max_col_width: None,
        });
        doc.push(Block::Callout {
            severity: Severity::Warn,
            text: "near stall".to_owned(),
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must contain no ANSI escapes; got: {out:?}"
        );
    }

    // ------------------------------------------------------------------
    // Table: col_header=value pairs joined by "; "
    // ------------------------------------------------------------------

    #[test]
    fn table_renders_one_line_per_row_with_eq_pairs() {
        let mut doc = Document::new(None);
        doc.push(Block::Table {
            headers: vec!["topic".to_owned(), "state".to_owned()],
            rows: vec![vec![
                Field::Id("alpha".to_owned()),
                Field::State(TopicState::Paused),
            ]],
            max_col_width: None,
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("topic=alpha; state=paused"),
            "table row must be col=val pairs joined by '; '; got: {out:?}"
        );
    }

    // ------------------------------------------------------------------
    // No padding
    // ------------------------------------------------------------------

    #[test]
    fn output_has_no_padding_runs() {
        let mut doc = Document::new(None);
        doc.push(Block::Table {
            headers: vec!["short".to_owned(), "col".to_owned()],
            rows: vec![
                vec![Field::Id("x".to_owned()), Field::Count(1)],
                vec![Field::Id("longer_value".to_owned()), Field::Count(2)],
            ],
            max_col_width: None,
        });
        let out = LlmRenderer::new().render(&doc);
        // No sequences of 3+ spaces (padding artefacts)
        assert!(
            !out.contains("   "),
            "LLM output must not contain padding runs; got: {out:?}"
        );
    }

    // ------------------------------------------------------------------
    // Deterministic ordering
    // ------------------------------------------------------------------

    #[test]
    fn key_values_preserve_insertion_order() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![
            ("z".to_owned(), Field::Plain("last".to_owned())),
            ("a".to_owned(), Field::Plain("first".to_owned())),
        ]));
        let out = LlmRenderer::new().render(&doc);
        let z_pos = out.find("z: last").expect("z must be present");
        let a_pos = out.find("a: first").expect("a must be present");
        assert!(z_pos < a_pos, "insertion order must be preserved");
    }

    // ------------------------------------------------------------------
    // Callout
    // ------------------------------------------------------------------

    #[test]
    fn callout_renders_as_severity_colon_text() {
        let mut doc = Document::new(None);
        doc.push(Block::Callout {
            severity: Severity::Bad,
            text: "something broke".to_owned(),
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("error: something broke"));
    }

    // ------------------------------------------------------------------
    // Diff
    // ------------------------------------------------------------------

    #[test]
    fn diff_lines_have_prefix_no_colour() {
        let mut doc = Document::new(None);
        doc.push(Block::Diff {
            hunks: vec![
                DiffLine::Added("new".to_owned()),
                DiffLine::Removed("old".to_owned()),
                DiffLine::Context("same".to_owned()),
            ],
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("+new"));
        assert!(out.contains("-old"));
        assert!(out.contains(" same"));
        assert!(!out.contains('\x1b'));
    }

    // ------------------------------------------------------------------
    // Empty
    // ------------------------------------------------------------------

    #[test]
    fn empty_renders_as_none() {
        let mut doc = Document::new(None);
        doc.push(Block::Empty("placeholder".to_owned()));
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("(none)"));
    }

    // ------------------------------------------------------------------
    // Section
    // ------------------------------------------------------------------

    #[test]
    fn section_renders_stable_label_and_children() {
        let mut doc = Document::new(None);
        doc.push(Block::Section {
            title: "Status".to_owned(),
            blocks: vec![Block::KeyValues(vec![(
                "state".to_owned(),
                Field::State(TopicState::Active),
            )])],
            accent: None,
        });
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("## Status"), "section must emit stable label");
        assert!(out.contains("state: active"), "section children must be rendered");
    }

    // ------------------------------------------------------------------
    // Gutter ignored
    // ------------------------------------------------------------------

    #[test]
    fn gutter_accent_ignored_in_llm_output() {
        let mut doc = Document::new(None);
        doc.accent = Some(Field::State(TopicState::Active));
        doc.push(Block::Paragraph("text".to_owned()));
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains("▏"),
            "LLM renderer must not emit the gutter glyph"
        );
    }

    // ------------------------------------------------------------------
    // Priority field
    // ------------------------------------------------------------------

    #[test]
    fn priority_field_renders_as_plain_label() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![(
            "priority".to_owned(),
            Field::Priority(Priority::High),
        )]));
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("priority: high"));
    }
}
