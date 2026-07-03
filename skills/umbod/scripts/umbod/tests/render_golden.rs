//! Cross-renderer golden test — locks all three render faces against one
//! representative [`Document`].
//!
//! A single test exercises [`HumanRenderer`], [`LlmRenderer`], and
//! indirectly [`JsonRenderer`] by building one document that exercises
//! every structurally-interesting block variant:
//!
//! - A document title (accent = `active` state gutter)
//! - A [`Block::Section`] with a [`Block::KeyValues`] containing a
//!   `Field::State` value
//! - A [`Block::Table`] with a state column
//! - A [`Block::List`]
//! - A [`Block::Callout`] (`Severity::Warn`)
//! - A [`Block::Empty`]
//!
//! **Assertions:**
//! - Human render: contains `▏` (gutter), contains a state SGR escape,
//!   does not contain any retired glyph.
//! - LLM render: contains neither `▏` nor any `\x1b` escape, does not
//!   contain a retired glyph.

use umbod::state::TopicState;
use umbod::ux::color::detect_for_writer;
use umbod::ux::render::doc::{Block, Document, Field, Severity};
use umbod::ux::render::human::HumanRenderer;
use umbod::ux::render::llm::LlmRenderer;

/// Retired glyphs that must never appear in any renderer's output.
const RETIRED_GLYPHS: &[&str] = &["✓", "✗", "⚠", "⏸", "🔒"];

/// Build the representative document used for all three golden assertions.
fn representative_doc() -> Document {
    let mut doc = Document::new(Some("Representative Topic".to_owned()));
    // Accent: active state → green gutter bar in human output
    doc.accent = Some(Field::State(TopicState::Active));

    // Section with KeyValues (includes a State field)
    doc.push(Block::Section {
        title: "Status".to_owned(),
        blocks: vec![Block::KeyValues(vec![
            ("state".to_owned(), Field::State(TopicState::Active)),
            ("priority".to_owned(), Field::Plain("high".to_owned())),
            ("open_questions".to_owned(), Field::Count(2)),
        ])],
        accent: None,
    });

    // Table with a State column (exercises the padded-state-column path)
    doc.push(Block::Table {
        headers: vec!["topic".to_owned(), "state".to_owned(), "count".to_owned()],
        rows: vec![
            vec![
                Field::Id("alpha".to_owned()),
                Field::State(TopicState::Active),
                Field::Count(3),
            ],
            vec![
                Field::Id("beta".to_owned()),
                Field::State(TopicState::Paused),
                Field::Count(0),
            ],
        ],
        max_col_width: None,
    });

    // List
    doc.push(Block::List {
        ordered: false,
        items: vec!["first item".to_owned(), "second item".to_owned()],
    });

    // Callout
    doc.push(Block::Callout {
        severity: Severity::Warn,
        text: "approaching stall threshold".to_owned(),
    });

    // Empty
    doc.push(Block::Empty("no escalation".to_owned()));

    doc
}

/// Human renderer with colour forced on (test harness captures stdout).
fn human_render(doc: &Document) -> String {
    let color = detect_for_writer(false, true);
    HumanRenderer::new(&color).render(doc)
}

/// LLM renderer (always uncoloured by design).
fn llm_render(doc: &Document) -> String {
    LlmRenderer::new().render(doc)
}

// ---------------------------------------------------------------------------
// Golden assertions — Human renderer
// ---------------------------------------------------------------------------

#[test]
fn human_render_contains_gutter_glyph() {
    let out = human_render(&representative_doc());
    assert!(
        out.contains("▏"),
        "human render must contain gutter glyph (▏) when document has an accent; got:\n{out}"
    );
}

#[test]
fn human_render_contains_state_sgr_escape() {
    let out = human_render(&representative_doc());
    // Active → green (SGR 32); the state column and the KV state field both use it.
    assert!(
        out.contains("\x1b[32m"),
        "human render must contain the active-state green SGR escape; got:\n{out}"
    );
}

#[test]
fn human_render_contains_no_retired_glyphs() {
    let out = human_render(&representative_doc());
    for glyph in RETIRED_GLYPHS {
        assert!(
            !out.contains(*glyph),
            "human render must not contain retired glyph `{glyph}`; got:\n{out}"
        );
    }
}

#[test]
fn human_render_has_dim_table_header() {
    let out = human_render(&representative_doc());
    // Table header uses paint_label → dim (SGR 2)
    assert!(
        out.contains("\x1b[2m"),
        "human render must contain dim SGR for table header; got:\n{out}"
    );
}

#[test]
fn human_render_list_items_indented() {
    let out = human_render(&representative_doc());
    assert!(
        out.contains("  - first item"),
        "human render must indent list items with l.indent; got:\n{out}"
    );
}

// ---------------------------------------------------------------------------
// Golden assertions — LLM renderer
// ---------------------------------------------------------------------------

#[test]
fn llm_render_has_no_ansi_escapes() {
    let out = llm_render(&representative_doc());
    assert!(
        !out.contains('\x1b'),
        "LLM render must contain no ANSI escape bytes; got:\n{out:?}"
    );
}

#[test]
fn llm_render_has_no_gutter_glyph() {
    let out = llm_render(&representative_doc());
    assert!(
        !out.contains("▏"),
        "LLM render must not contain the gutter glyph; got:\n{out}"
    );
}

#[test]
fn llm_render_contains_no_retired_glyphs() {
    let out = llm_render(&representative_doc());
    for glyph in RETIRED_GLYPHS {
        assert!(
            !out.contains(*glyph),
            "LLM render must not contain retired glyph `{glyph}`; got:\n{out}"
        );
    }
}

#[test]
fn llm_render_key_values_flat() {
    let out = llm_render(&representative_doc());
    assert!(
        out.contains("state: active"),
        "LLM render must emit flat key:value for state; got:\n{out}"
    );
}

#[test]
fn llm_render_table_col_eq_pairs() {
    let out = llm_render(&representative_doc());
    assert!(
        out.contains("topic=alpha; state=active; count=3"),
        "LLM render table must use col=val; pairs; got:\n{out}"
    );
}

#[test]
fn llm_render_section_stable_label() {
    let out = llm_render(&representative_doc());
    assert!(
        out.contains("## Status"),
        "LLM render must emit stable section label; got:\n{out}"
    );
}

// ---------------------------------------------------------------------------
// Cross-renderer consistency: neither face has retired glyphs
// ---------------------------------------------------------------------------

#[test]
fn neither_renderer_emits_any_retired_glyph() {
    let doc = representative_doc();
    let human = human_render(&doc);
    let llm = llm_render(&doc);
    for glyph in RETIRED_GLYPHS {
        assert!(
            !human.contains(*glyph),
            "human render must not contain retired glyph `{glyph}`"
        );
        assert!(
            !llm.contains(*glyph),
            "LLM render must not contain retired glyph `{glyph}`"
        );
    }
}
