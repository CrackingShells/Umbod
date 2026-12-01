//! Audience-agnostic presentation model consumed by all three renderers.
//!
//! A [`Document`] is the single source of truth built by every command
//! handler and consumed by the human, JSON, and LLM renderers. No
//! rendering logic lives here — pure data.
//!
//! ## Design rationale
//!
//! Keeping the presentation model separate from the rendering pass lets
//! a command build one [`Document`] and have each renderer interpret the
//! semantic types (`Field::State`, `Field::Priority`, etc.) without the
//! handler re-deriving colour or serialisation decisions. This is the
//! "render-from-model" pattern described in R01 §"Target architecture".
//!
//! ## Builder pattern
//!
//! Create a [`Document`] and push blocks onto it:
//!
//! ```text
//! let mut doc = Document::new(Some("My heading".to_owned()));
//! doc.push(Block::Paragraph("Hello, world".to_owned()));
//! ```

use std::path::PathBuf;

use crate::state::{Priority, TopicState};

/// Glyphs retired by the output-UX canon and forbidden in ALL rendered
/// output, on every face (human, JSON, LLM/Markdown).
///
/// Authority: `__canons__/wkas-output-ux/00-tokens_v0.md`, "Marker set"
/// section — status is conveyed by a coloured word, never a glyph, because
/// a glyph that merely restates what colour+word already convey reads as
/// toy-like. `→` (U+2192, state transitions) is the one sanctioned
/// standalone glyph and is deliberately absent from this list.
///
/// This is the single source of truth for the retired set: both the human
/// renderer's own tests and the `docs/cli.md` fidelity guard in
/// `tests/help_smoke.rs` assert against this constant so the two checks
/// can never silently drift apart.
pub const RETIRED_GLYPHS: &[&str] = &["✓", "✗", "⚠", "⏸", "🔒"];

/// The top-level presentation model returned by every command handler.
///
/// `title` is an optional banner used by the human renderer as a section
/// heading and by the LLM renderer as a Markdown `#` heading. `blocks`
/// is an ordered sequence of content blocks.
///
/// The optional `accent` field is used by the human renderer to paint a
/// coloured left-gutter bar (`▏`) alongside every emitted line.  Set it
/// to `Field::State(…)` for `show`-style output or `Field::Severity(…)`
/// for summary / error blocks.  When `None` no gutter is emitted.
#[derive(Debug, Clone)]
pub struct Document {
    /// Optional document-level title / banner.
    pub title: Option<String>,
    /// Ordered content blocks.
    pub blocks: Vec<Block>,
    /// Optional accent for the left gutter bar.  `None` = no gutter.
    pub accent: Option<Field>,
}

impl Document {
    /// Create an empty document with an optional title and no accent.
    #[must_use]
    pub fn new(title: Option<String>) -> Self {
        Self {
            title,
            blocks: Vec::new(),
            accent: None,
        }
    }

    /// Set the document-level accent and return `&mut self` for chaining.
    pub fn with_accent(&mut self, accent: Field) -> &mut Self {
        self.accent = Some(accent);
        self
    }

    /// Append `block` to the document and return `&mut self` for chaining.
    pub fn push(&mut self, block: Block) -> &mut Self {
        self.blocks.push(block);
        self
    }
}

/// A single content unit inside a [`Document`].
///
/// Each variant carries enough semantic information for a renderer to
/// apply the appropriate presentation policy (colour, indentation,
/// serialisation key) without re-deriving intent from the data.
// EXHAUSTIVE: the block set is the public render contract; new block
// types are deliberate UX additions not forward-compat extension points.
#[derive(Debug, Clone)]
pub enum Block {
    /// A section heading at the given `level` (1 = H1, 2 = H2, …).
    Heading {
        /// Heading level: 1 for `#`, 2 for `##`, etc.
        level: u8,
        /// Heading text (plain — no inline markup).
        text: String,
    },
    /// A nested container grouping blocks under a titled section.
    Section {
        /// Section title (displayed as a sub-heading by renderers).
        title: String,
        /// Child blocks.
        blocks: Vec<Block>,
        /// Optional accent for the left gutter bar within this section.
        /// Overrides the document-level accent for child blocks.
        accent: Option<Field>,
    },
    /// A single paragraph of free-form text.
    Paragraph(String),
    /// A list of key–value pairs with semantic [`Field`] values.
    KeyValues(Vec<(String, Field)>),
    /// A table with named columns and typed cells.
    Table {
        /// Column header labels.
        headers: Vec<String>,
        /// Table rows; each row has the same number of cells as `headers`.
        rows: Vec<Vec<Field>>,
        /// Optional per-column max display width (human renderer only).
        ///
        /// `None` preserves the historical uncapped behaviour — every
        /// column widens to fit its longest cell. `Some(cap)` truncates
        /// any PLAIN cell text longer than `cap` characters (ASCII `"..."`
        /// suffix) before column-width computation, except the hued state
        /// column, which is always exempt. Machine faces (`llm`, `json`)
        /// ignore this field and always emit full untruncated text.
        max_col_width: Option<usize>,
    },
    /// A bullet or numbered list of plain strings.
    List {
        /// `true` for a numbered/ordered list; `false` for bullets.
        ordered: bool,
        /// List items (plain text).
        items: Vec<String>,
    },
    /// A highlighted callout box / banner (warnings, errors, info).
    Callout {
        /// Severity determines the colour the human renderer applies.
        severity: Severity,
        /// Callout message text.
        text: String,
    },
    /// A unified diff displayed as coloured hunks.
    Diff {
        /// Ordered diff lines.
        hunks: Vec<DiffLine>,
    },
    /// A pre-rendered Markdown string passed through verbatim by the LLM
    /// renderer and stripped to plain text by the human renderer.
    Markdown(String),
    /// A labelled placeholder for content that is intentionally absent.
    ///
    /// The `String` is a human-readable reason (e.g. `"no open questions"`).
    Empty(String),
}

/// Severity level for a [`Block::Callout`].
///
/// Each variant maps to a canonical SGR colour via [`crate::ux::color`].
// EXHAUSTIVE: four severity levels cover the full range of callout
// urgency; a fifth would require a new canon colour role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Informational — neutral styling.
    Info,
    /// Success / healthy — green styling.
    Ok,
    /// Warning / soft risk — yellow styling.
    Warn,
    /// Error / hard block — red styling.
    Bad,
}

/// A semantically-typed cell value used in [`Block::KeyValues`] and
/// [`Block::Table`] rows.
///
/// Carrying semantic type lets each renderer decide its own presentation
/// policy: the human renderer colours [`Field::State`] via
/// [`crate::ux::color::paint_state`]; the JSON renderer serialises it as
/// a string; the LLM renderer uses the canonical label.
// EXHAUSTIVE: the field type set is the presentation contract for all
// three renderers; adding a new variant is a deliberate schema change.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// A [`TopicState`] value.
    State(TopicState),
    /// A [`Priority`] value.
    Priority(Priority),
    /// A non-negative integer count (e.g. open question count).
    Count(u64),
    /// A stable identifier (e.g. topic slug, question id).
    Id(String),
    /// A stable identifier painted by an associated topic state (e.g. a
    /// project name coloured by its most urgent topic).
    ///
    /// The human renderer paints `text` in the state's colour, or muted
    /// when `state` is `None`; the LLM renderer states the state as a word
    /// next to the cell (`state=<kebab|none>`).
    StatedId {
        /// Display text (e.g. a project name).
        text: String,
        /// The state that colours `text`; `None` paints it muted.
        state: Option<TopicState>,
    },
    /// A filesystem path.
    Path(PathBuf),
    /// A short outcome / result string (e.g. cycle outcome label).
    Outcome(String),
    /// Untyped plain text that does not fit a richer variant.
    Plain(String),
    /// Severity-coloured text (e.g. stall word, escalation flag).
    ///
    /// The human renderer paints `text` in the canonical tier colour for
    /// `severity` (via [`crate::ux::color::ColorConfig::paint_tier`]); the
    /// LLM renderer emits `text` uncoloured. Used wherever the canon
    /// requires colour+word to carry severity — never a glyph.
    Severity {
        /// Display text (e.g. `"near-stall"`, `"yes"`).
        text: String,
        /// Severity level that drives the colour tier selection.
        severity: Severity,
    },
}

/// A single line in a [`Block::Diff`] hunk.
// EXHAUSTIVE: diff lines have exactly three kinds (added/removed/context).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// A line that was added (`+` prefix in unified diff).
    Added(String),
    /// A line that was removed (`-` prefix in unified diff).
    Removed(String),
    /// An unchanged context line (` ` prefix in unified diff).
    Context(String),
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Priority, TopicState};
    use std::path::PathBuf;

    #[test]
    fn document_push_builder() {
        let mut doc = Document::new(Some("Test document".to_owned()));
        doc.push(Block::Heading {
            level: 1,
            text: "Section one".to_owned(),
        });
        assert_eq!(doc.blocks.len(), 1);
        assert!(doc.title.as_deref() == Some("Test document"));
    }

    #[test]
    fn document_with_table_and_key_values() {
        let mut doc = Document::new(None);

        // Table block
        doc.push(Block::Table {
            headers: vec!["Topic".to_owned(), "State".to_owned(), "Priority".to_owned()],
            rows: vec![
                vec![
                    Field::Id("alpha".to_owned()),
                    Field::State(TopicState::Active),
                    Field::Priority(Priority::High),
                ],
                vec![
                    Field::Id("beta".to_owned()),
                    Field::State(TopicState::Paused),
                    Field::Priority(Priority::Normal),
                ],
            ],
            max_col_width: None,
        });

        // KeyValues block
        doc.push(Block::KeyValues(vec![
            ("count".to_owned(), Field::Count(2)),
            (
                "path".to_owned(),
                Field::Path(PathBuf::from("/workspace/alpha")),
            ),
            ("outcome".to_owned(), Field::Outcome("open".to_owned())),
            ("note".to_owned(), Field::Plain("no issues".to_owned())),
        ]));

        assert_eq!(doc.blocks.len(), 2);

        // Verify table row count
        if let Block::Table { rows, .. } = &doc.blocks[0] {
            assert_eq!(rows.len(), 2);
        } else {
            panic!("expected Table block");
        }

        // Verify key-values length
        if let Block::KeyValues(pairs) = &doc.blocks[1] {
            assert_eq!(pairs.len(), 4);
        } else {
            panic!("expected KeyValues block");
        }
    }
}
