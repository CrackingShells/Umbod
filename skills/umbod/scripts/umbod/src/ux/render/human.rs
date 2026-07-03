//! Canon ANSI renderer for [`Document`] values.
//!
//! [`HumanRenderer`] is the single authority for human-readable terminal
//! output. Every command that emits human output builds one [`Document`]
//! and passes it here; this renderer applies the umbod output canon
//! (`__canons__/umbod-output-ux/00-tokens_v0.md` + `00-guidelines_v0.md`)
//! without re-deriving any styling decision at the call site.
//!
//! ## Canon compliance
//!
//! | Block | Canon rule applied |
//! |---|---|
//! | `Document.title` | `t.h1`: bold + accent blue (`1;34`) |
//! | `Heading` level 1 | `t.h1` |
//! | `Heading` level ≥2 | `t.h2`: bold (`1`) |
//! | `KeyValues` | `l.indent` rows; dim label, typed value |
//! | `Table` | dim header; left-padded columns + `l.col-gap`; one state column hued |
//! | `List` | `l.indent` + `-` bullet |
//! | `Callout` | severity-coloured WORD prefix, no glyph |
//! | `Diff` | `+` lines green, `-` lines red |
//! | `Markdown` | passed through [`super::markdown::render_markdown`] |
//! | `Empty` | dim `(none)` or provided placeholder |
//! | Gutter | `▏` (U+258F) + `l.gutter-pad` if accent is set |
//!
//! ## Gutter
//!
//! When the [`Document`] or a [`Block::Section`] carries an `accent`
//! field every emitted line is prefixed with the `m.gutter` bar `▏`
//! painted in the accent's colour and one space (`l.gutter-pad`).

use crate::state::{Priority, TopicState};
use crate::ux::color::{
    paint_accent_glyph, paint_h1, paint_h2, paint_label, paint_muted, paint_path, paint_state,
    ColorConfig,
};
use crate::ux::render::doc::{Block, DiffLine, Document, Field, Severity};
use crate::ux::render::markdown::render_markdown;

/// The gutter bar glyph (U+258F LEFT ONE EIGHTH BLOCK).
const GUTTER_GLYPH: &str = "▏";
/// `l.gutter-pad`: one space between the gutter bar and content.
const GUTTER_PAD: &str = " ";
/// `l.indent`: two spaces per hierarchy level.
const INDENT: &str = "  ";
/// `l.col-gap`: two spaces minimum between table columns.
const COL_GAP: usize = 2;

/// Renders a [`Document`] to canon-compliant human ANSI output.
///
/// Thread the [`ColorConfig`] produced by [`crate::ux::color::detect`]
/// into this renderer so every colour decision is gated by the same
/// `--no-color` / `NO_COLOR` / isatty chain.
pub struct HumanRenderer<'a> {
    /// Colour configuration for the render pass.
    pub color: &'a ColorConfig,
    /// Optional hard-wrap width (in characters) for `Block::Paragraph`
    /// text. `None` (the default via [`HumanRenderer::new`]) preserves
    /// today's single-line-per-paragraph behaviour byte-for-byte; only
    /// [`HumanRenderer::with_width`] opts a call site into wrapping.
    /// This field is currently write-only from callers' perspective —
    /// no command wires it up yet, so production output is unchanged
    /// until a later increment opts a view in.
    pub wrap_width: Option<usize>,
}

impl<'a> HumanRenderer<'a> {
    /// Default per-column max display width (in characters) for
    /// [`Block::Table`] blocks that opt into capping.
    ///
    /// Source builders that emit tables with columns liable to run long
    /// (free-text prompts, HANDOFF summaries) should set
    /// `max_col_width: Some(Self::DEFAULT_MAX_COL_WIDTH)` rather than
    /// picking their own number, so every capped table in the CLI shares
    /// one canon-sanctioned width.
    pub const DEFAULT_MAX_COL_WIDTH: usize = 60;

    /// Create a new renderer backed by `color`.
    ///
    /// Paragraphs render on a single line (no wrapping), matching the
    /// renderer's historical behaviour exactly.
    #[must_use]
    pub fn new(color: &'a ColorConfig) -> Self {
        Self {
            color,
            wrap_width: None,
        }
    }

    /// Create a renderer that hard-wraps `Block::Paragraph` text to
    /// `width` characters.
    ///
    /// `width` is clamped to a minimum of 20 characters so a caller
    /// passing an unreasonably small terminal width does not collapse
    /// paragraphs into a near-vertical column of single words.
    #[must_use]
    pub fn with_width(color: &'a ColorConfig, width: usize) -> Self {
        Self {
            color,
            wrap_width: Some(width.max(20)),
        }
    }

    /// Render `doc` to a terminal-legible ANSI string.
    ///
    /// The returned string ends with a single newline (unless `doc` is
    /// entirely empty, in which case the string is also empty).
    #[must_use]
    pub fn render(&self, doc: &Document) -> String {
        let mut out = String::new();

        // Document-level title → t.h1
        if let Some(title) = &doc.title {
            let line = paint_h1(title, self.color);
            out.push_str(&with_gutter(line, doc.accent.as_ref(), self.color));
            out.push('\n');
        }

        for block in &doc.blocks {
            self.render_block(block, &mut out, doc.accent.as_ref());
        }

        out
    }

    // ------------------------------------------------------------------
    // Block dispatch
    // ------------------------------------------------------------------

    /// Render a single [`Block`] into `out`, using `accent` for the
    /// gutter when the block itself does not carry one.
    fn render_block(&self, block: &Block, out: &mut String, accent: Option<&Field>) {
        match block {
            Block::Heading { level, text } => {
                self.render_heading(*level, text, out, accent);
            }
            Block::Section {
                title,
                blocks,
                accent: section_accent,
            } => {
                // Section heading → t.h2
                let line = paint_h2(title, self.color);
                out.push_str(&with_gutter(line, accent, self.color));
                out.push('\n');
                // Child blocks inherit the section accent (overrides doc accent).
                // EXPLICIT: `section_accent.as_ref()` is `None` when the
                // section carries no accent — callers fall back to the doc accent.
                let effective = section_accent.as_ref().or(accent);
                for child in blocks {
                    self.render_block(child, out, effective);
                }
                // l.section-gap: one blank line after a section
                out.push('\n');
            }
            Block::Paragraph(text) => {
                self.render_paragraph(text, out, accent);
            }
            Block::KeyValues(pairs) => {
                self.render_key_values(pairs, out, accent);
            }
            Block::Table {
                headers,
                rows,
                max_col_width,
            } => {
                self.render_table(headers, rows, *max_col_width, out, accent);
            }
            Block::List { items, .. } => {
                self.render_list(items, out, accent);
            }
            Block::Callout { severity, text } => {
                self.render_callout(*severity, text, out, accent);
            }
            Block::Diff { hunks } => {
                self.render_diff(hunks, out, accent);
            }
            Block::Markdown(src) => {
                let rendered = render_markdown(src, self.color);
                for line in rendered.lines() {
                    out.push_str(&with_gutter(line.to_owned(), accent, self.color));
                    out.push('\n');
                }
            }
            Block::Empty(placeholder) => {
                let text = if placeholder.is_empty() {
                    "(none)".to_owned()
                } else {
                    placeholder.clone()
                };
                let muted = paint_muted(&text, self.color);
                out.push_str(&with_gutter(muted, accent, self.color));
                out.push('\n');
            }
        }
    }

    // ------------------------------------------------------------------
    // Per-block renderers
    // ------------------------------------------------------------------

    fn render_heading(
        &self,
        level: u8,
        text: &str,
        out: &mut String,
        accent: Option<&Field>,
    ) {
        let line = if level == 1 {
            paint_h1(text, self.color)
        } else {
            paint_h2(text, self.color)
        };
        out.push_str(&with_gutter(line, accent, self.color));
        out.push('\n');
    }

    /// Render a `Block::Paragraph`.
    ///
    /// When `self.wrap_width` is `None` this reproduces the historical
    /// single-line behaviour exactly: the raw text is gutter-wrapped
    /// and emitted as one line. When `Some(w)`, the text is hard-wrapped
    /// to `w` characters via [`wrap_text`] and each resulting physical
    /// line is gutter-wrapped independently, so wrapped lines stay
    /// aligned under the gutter exactly as the single-line path does.
    fn render_paragraph(&self, text: &str, out: &mut String, accent: Option<&Field>) {
        let Some(width) = self.wrap_width else {
            out.push_str(&with_gutter(text.to_owned(), accent, self.color));
            out.push('\n');
            return;
        };
        for line in wrap_text(text, width) {
            out.push_str(&with_gutter(line, accent, self.color));
            out.push('\n');
        }
    }

    fn render_key_values(
        &self,
        pairs: &[(String, Field)],
        out: &mut String,
        accent: Option<&Field>,
    ) {
        for (key, value) in pairs {
            let label = paint_label(&format!("{key}:"), self.color);
            let val_str = self.render_field(value);
            let line = format!("{INDENT}{label} {val_str}");
            out.push_str(&with_gutter(line, accent, self.color));
            out.push('\n');
        }
    }

    fn render_table(
        &self,
        headers: &[String],
        rows: &[Vec<Field>],
        max_col_width: Option<usize>,
        out: &mut String,
        accent: Option<&Field>,
    ) {
        if headers.is_empty() {
            return;
        }

        let col_count = headers.len();

        // Identify the first State-typed column (the one state column hued).
        // EXPLICIT: only the first state column is coloured per canon Ch.5.
        // Computed before the width pass because the state column is exempt
        // from `max_col_width` capping.
        let state_col: Option<usize> = rows.iter().flat_map(|r| r.iter().enumerate()).find_map(
            |(ci, f)| {
                if matches!(f, Field::State(_)) {
                    Some(ci)
                } else {
                    None
                }
            },
        );

        // Compute plain-text column widths (pad on plain text, then wrap in
        // colour). Non-state columns are truncated to `max_col_width` (when
        // set) BEFORE the width max is taken, so the cap actually bounds
        // the rendered column rather than just the padding target.
        let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
        for row in rows {
            for (ci, cell) in row.iter().enumerate() {
                if ci < col_count {
                    let plain = self.field_plain(cell);
                    let plain = if Some(ci) == state_col {
                        plain
                    } else {
                        cap_plain(&plain, max_col_width)
                    };
                    widths[ci] = widths[ci].max(plain.chars().count());
                }
            }
        }

        // Header row (dim)
        let header_line: String = headers
            .iter()
            .enumerate()
            .map(|(ci, h)| {
                let plain_padded = format!("{h:<width$}", width = widths[ci]);
                paint_label(&plain_padded, self.color)
            })
            .collect::<Vec<_>>()
            .join(&" ".repeat(COL_GAP));
        out.push_str(&with_gutter(header_line, accent, self.color));
        out.push('\n');

        // Data rows
        for row in rows {
            let cells: Vec<String> = (0..col_count)
                .map(|ci| {
                    let field = row.get(ci);
                    let width = widths[ci];
                    // Pad on the PLAIN string, then wrap in colour.
                    // This mirrors status.rs::display_padded — ANSI bytes
                    // must not be counted in the column width.
                    if Some(ci) == state_col {
                        let plain = field.map_or_else(String::new, |f| self.field_plain(f));
                        if let Some(Field::State(s)) = field {
                            display_padded(&plain, &paint_state(*s, self.color), width)
                        } else {
                            format!("{plain:<width$}")
                        }
                    } else {
                        let uncapped_plain = field.map_or_else(String::new, |f| self.field_plain(f));
                        let plain = cap_plain(&uncapped_plain, max_col_width);
                        let was_truncated = plain.chars().count() < uncapped_plain.chars().count();
                        // A capped cell paints the CAPPED plain text so
                        // `display_padded`'s invariant (raw is the plain of
                        // styled) holds; prompts are `Field::Plain` and thus
                        // usually uncoloured, so this is a no-op for them.
                        let styled = if was_truncated {
                            plain.clone()
                        } else {
                            field.map_or_else(String::new, |f| self.render_field(f))
                        };
                        display_padded(&plain, &styled, width)
                    }
                })
                .collect();
            let row_line = cells.join(&" ".repeat(COL_GAP));
            out.push_str(&with_gutter(row_line, accent, self.color));
            out.push('\n');
        }
    }

    fn render_list(&self, items: &[String], out: &mut String, accent: Option<&Field>) {
        for item in items {
            let line = format!("{INDENT}- {item}");
            out.push_str(&with_gutter(line, accent, self.color));
            out.push('\n');
        }
    }

    fn render_callout(
        &self,
        severity: Severity,
        text: &str,
        out: &mut String,
        accent: Option<&Field>,
    ) {
        // Severity → coloured WORD prefix (no glyph, per canon marker set).
        let (word, tier) = severity_word(severity);
        let prefix = self.color.paint_tier(tier, word);
        let line = format!("{prefix}: {text}");
        out.push_str(&with_gutter(line, accent, self.color));
        out.push('\n');
    }

    fn render_diff(&self, hunks: &[DiffLine], out: &mut String, accent: Option<&Field>) {
        use crate::ux::color::Tier;
        for hunk in hunks {
            let line = match hunk {
                DiffLine::Added(s) => self.color.paint_tier(Tier::Active, &format!("+{s}")),
                DiffLine::Removed(s) => self.color.paint_tier(Tier::Bad, &format!("-{s}")),
                DiffLine::Context(s) => format!(" {s}"),
            };
            out.push_str(&with_gutter(line, accent, self.color));
            out.push('\n');
        }
    }

    // ------------------------------------------------------------------
    // Field helpers
    // ------------------------------------------------------------------

    /// Render a [`Field`] to its styled string, using `self.color`.
    fn render_field(&self, field: &Field) -> String {
        use crate::ux::render::doc::Severity as DocSeverity;
        match field {
            Field::State(s) => paint_state(*s, self.color),
            Field::Priority(p) => paint_muted(priority_label(*p), self.color),
            Field::Count(n) => n.to_string(),
            Field::Id(s) => paint_muted(s, self.color),
            Field::Path(p) => paint_path(p, self.color),
            Field::Outcome(s) | Field::Plain(s) => s.clone(),
            Field::Severity { text, severity } => {
                use crate::ux::color::Tier;
                // Severity → Tier: Ok→Active, Warn→Warn, Bad→Bad, Info→Plain
                let tier = match severity {
                    DocSeverity::Ok => Tier::Active,
                    DocSeverity::Warn => Tier::Warn,
                    DocSeverity::Bad => Tier::Bad,
                    DocSeverity::Info => Tier::Plain,
                };
                self.color.paint_tier(tier, text)
            }
        }
    }

    /// Plain (unstyled) string for a [`Field`], used for column-width math.
    fn field_plain(&self, field: &Field) -> String {
        match field {
            Field::State(s) => state_plain(*s).to_owned(),
            Field::Priority(p) => priority_label(*p).to_owned(),
            Field::Count(n) => n.to_string(),
            Field::Id(s) | Field::Outcome(s) | Field::Plain(s) => s.clone(),
            Field::Path(p) => p.display().to_string(),
            Field::Severity { text, .. } => text.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Gutter helpers
// ---------------------------------------------------------------------------

/// Prefix `line` with a coloured `▏ ` gutter when `accent` is `Some`.
///
/// The accent field is interpreted as a colour source via
/// [`paint_accent_glyph`]:
/// - `Field::State(s)` → per-state SGR colour
/// - Any other field → plain glyph (no colour wrapping)
fn with_gutter(line: String, accent: Option<&Field>, color: &ColorConfig) -> String {
    let Some(acc) = accent else {
        return line;
    };
    let gutter_colored = paint_gutter_for_accent(acc, color);
    format!("{gutter_colored}{GUTTER_PAD}{line}")
}

/// Return a coloured (or plain) gutter bar for the given accent [`Field`].
///
/// Delegates to [`paint_accent_glyph`] so all SGR emission stays inside
/// `ux::color` — no escape literals are constructed here.
fn paint_gutter_for_accent(accent: &Field, color: &ColorConfig) -> String {
    paint_accent_glyph(accent, GUTTER_GLYPH, color)
}

// ---------------------------------------------------------------------------
// Paragraph wrapping
// ---------------------------------------------------------------------------

/// Hard-wrap `text` to `width` characters, preserving embedded newlines
/// as paragraph breaks.
///
/// `text` is first split on `'\n'`; each segment is wrapped independently
/// so a blank line (an empty segment) survives as a blank output line.
/// Within a segment, words (split on whitespace) are packed greedily: a
/// word is appended to the current line if it fits within `width`,
/// otherwise the current line is flushed and the word starts a new one.
///
/// A single word longer than `width` is kept intact on its own line
/// (this function never hard-splits mid-word), so it may overflow the
/// requested width — this is a deliberate simplicity trade-off, not a
/// bug: hard-splitting a URL or identifier mid-token would make it
/// unreadable/uncopyable, which is worse than an occasional long line.
///
/// Width is measured in `chars()`, consistent with the rest of this
/// module (e.g. [`display_padded`]), so multi-byte UTF-8 text wraps by
/// character count rather than by byte count.
fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for segment in text.split('\n') {
        if segment.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in segment.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
                continue;
            }
            let would_be = current.chars().count() + 1 + word.chars().count();
            if would_be <= width {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
            }
        }
        lines.push(current);
    }
    lines
}

// ---------------------------------------------------------------------------
// Misc helpers
// ---------------------------------------------------------------------------

/// Apply [`truncate_cell`] to `plain` when `cap` is `Some`; otherwise
/// return `plain` unchanged.
///
/// Thin dispatch so `render_table` reads as "cap this cell" at each call
/// site instead of repeating the `Option` match.
fn cap_plain(plain: &str, cap: Option<usize>) -> String {
    match cap {
        Some(cap) => truncate_cell(plain, cap),
        None => plain.to_owned(),
    }
}

/// Truncate `plain` to at most `cap` characters, appending an ASCII
/// `"..."` ellipsis (three periods — never the Unicode `…`, which is
/// retired per the canon glyph set) when truncation actually occurs.
///
/// UTF-8 safe: works in `chars()` units, matching this module's
/// `chars().count()` width discipline, so multi-byte characters are never
/// split mid-codepoint.
///
/// If `cap <= 3` there is no room for the ellipsis; degrade gracefully by
/// taking exactly `cap` characters with no suffix.
fn truncate_cell(plain: &str, cap: usize) -> String {
    let char_count = plain.chars().count();
    if char_count <= cap {
        return plain.to_owned();
    }
    if cap <= 3 {
        return plain.chars().take(cap).collect();
    }
    let mut truncated: String = plain.chars().take(cap - 3).collect();
    truncated.push_str("...");
    truncated
}

/// Build a string that pads `painted` so the *visible* width matches
/// `width`, accounting for the unstyled `raw` baseline.
///
/// Mirrors `status.rs::display_padded` — ANSI escape bytes must not be
/// counted in the column width (canon Ch.5 "pad the plain text, then
/// wrap in colour").
fn display_padded(raw: &str, painted: &str, width: usize) -> String {
    let raw_w = raw.chars().count();
    if raw_w >= width {
        return painted.to_owned();
    }
    let pad = width - raw_w;
    format!("{painted}{:pad$}", "", pad = pad)
}

/// Canonical word and tier for a [`Severity`] variant (callout prefix).
///
/// Returns `(word, tier)`. The word is all lowercase; it is the sole
/// visual signal together with colour — no glyph is emitted (canon Ch.4).
fn severity_word(sev: Severity) -> (&'static str, crate::ux::color::Tier) {
    use crate::ux::color::Tier;
    match sev {
        Severity::Info => ("info", Tier::Plain),
        Severity::Ok => ("ok", Tier::Active),
        Severity::Warn => ("warn", Tier::Warn),
        Severity::Bad => ("error", Tier::Bad),
    }
}

/// Plain label for a [`TopicState`].
const fn state_plain(state: TopicState) -> &'static str {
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

/// Plain label for a [`Priority`].
const fn priority_label(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}


// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TopicState;
    use crate::ux::color::{detect_for_writer, ColorConfig};
    use crate::ux::render::doc::{Block, DiffLine, Document, Field, Severity};
    use std::path::PathBuf;

    fn color_on() -> ColorConfig {
        detect_for_writer(false, true)
    }

    fn color_off() -> ColorConfig {
        ColorConfig::disabled()
    }

    // ------------------------------------------------------------------
    // Heading variants
    // ------------------------------------------------------------------

    #[test]
    fn h1_title_renders_bold_accent_blue() {
        let doc = Document::new(Some("My Topic".to_owned()));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[1;34m"), "h1 must be bold+accent blue");
        assert!(out.contains("My Topic"));
    }

    #[test]
    fn heading_block_level1_uses_h1() {
        let mut doc = Document::new(None);
        doc.push(Block::Heading {
            level: 1,
            text: "Title".to_owned(),
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[1;34m"));
    }

    #[test]
    fn heading_block_level2_uses_bold_only() {
        let mut doc = Document::new(None);
        doc.push(Block::Heading {
            level: 2,
            text: "Section".to_owned(),
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        // h2 is \x1b[1m not \x1b[1;34m
        assert!(out.contains("\x1b[1m"), "h2 must be bold");
        assert!(!out.contains("1;34"), "h2 must not use accent blue");
    }

    // ------------------------------------------------------------------
    // KeyValues
    // ------------------------------------------------------------------

    #[test]
    fn key_values_label_is_dim() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![(
            "state".to_owned(),
            Field::State(TopicState::Active),
        )]));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[2m"), "KV label must be dim");
    }

    #[test]
    fn key_values_state_field_gets_state_colour() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![(
            "state".to_owned(),
            Field::State(TopicState::Active),
        )]));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        // Active → green (32)
        assert!(out.contains("\x1b[32m"), "active state must be green");
    }

    #[test]
    fn key_values_path_field_renders_cyan_path() {
        let mut doc = Document::new(None);
        doc.push(Block::KeyValues(vec![(
            "path".to_owned(),
            Field::Path(PathBuf::from("/work/topic")),
        )]));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("/work/topic"));
    }

    // ------------------------------------------------------------------
    // Table
    // ------------------------------------------------------------------

    #[test]
    fn table_header_row_is_dim() {
        let mut doc = Document::new(None);
        doc.push(Block::Table {
            headers: vec!["topic".to_owned(), "state".to_owned()],
            rows: vec![vec![
                Field::Id("alpha".to_owned()),
                Field::State(TopicState::Active),
            ]],
            max_col_width: None,
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        // The header row contains dim SGR
        assert!(out.contains("\x1b[2m"), "table header must be dim");
    }

    #[test]
    fn table_state_column_is_coloured() {
        let mut doc = Document::new(None);
        doc.push(Block::Table {
            headers: vec!["topic".to_owned(), "state".to_owned()],
            rows: vec![vec![
                Field::Id("alpha".to_owned()),
                Field::State(TopicState::Active),
            ]],
            max_col_width: None,
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        // Active → green (32)
        assert!(out.contains("\x1b[32m"), "state column must be green for active");
    }

    #[test]
    fn table_max_col_width_truncates_human_but_not_llm() {
        use crate::ux::render::llm::LlmRenderer;

        let long_prompt = "x".repeat(40);
        let build_doc = || {
            let mut doc = Document::new(None);
            doc.push(Block::Table {
                headers: vec!["topic".to_owned(), "prompt".to_owned()],
                rows: vec![vec![
                    Field::Id("alpha".to_owned()),
                    Field::Plain(long_prompt.clone()),
                ]],
                max_col_width: Some(10),
            });
            doc
        };

        let human_out = HumanRenderer::new(&color_off()).render(&build_doc());
        assert!(
            human_out.contains("..."),
            "human render must truncate a cell longer than max_col_width with ASCII ...; got:\n{human_out}"
        );
        assert!(
            !human_out.contains(&long_prompt),
            "human render must not contain the full untruncated string; got:\n{human_out}"
        );

        let llm_out = LlmRenderer::new().render(&build_doc());
        assert!(
            llm_out.contains(&long_prompt),
            "LLM render of the same Document must contain the full untruncated string; got:\n{llm_out}"
        );
    }

    // ------------------------------------------------------------------
    // List
    // ------------------------------------------------------------------

    #[test]
    fn list_items_get_indent_and_dash() {
        let mut doc = Document::new(None);
        doc.push(Block::List {
            ordered: false,
            items: vec!["alpha".to_owned(), "beta".to_owned()],
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("  - alpha"), "list item must have l.indent + dash");
        assert!(out.contains("  - beta"));
    }

    // ------------------------------------------------------------------
    // Callout
    // ------------------------------------------------------------------

    #[test]
    fn callout_warn_uses_yellow_word_prefix() {
        let mut doc = Document::new(None);
        doc.push(Block::Callout {
            severity: Severity::Warn,
            text: "near stall".to_owned(),
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        // warn → yellow (33)
        assert!(out.contains("\x1b[33m"), "warn callout must have yellow");
        assert!(!out.contains('⚠'), "retired glyph must not appear");
    }

    #[test]
    fn callout_bad_uses_red_word_prefix_no_glyph() {
        let mut doc = Document::new(None);
        doc.push(Block::Callout {
            severity: Severity::Bad,
            text: "blocked".to_owned(),
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[31m"), "bad callout must have red");
        // Check that no retired glyph appears
        for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
            assert!(!out.contains(g), "retired glyph `{g}` must not appear");
        }
    }

    // ------------------------------------------------------------------
    // Paragraph wrapping
    // ------------------------------------------------------------------

    /// A paragraph text long enough to require wrapping at width 40.
    const LONG_PARAGRAPH: &str = "the quick brown fox jumps over the lazy \
        dog and then keeps running past the barn toward the distant hills";

    #[test]
    fn with_width_wraps_long_paragraph_into_multiple_lines() {
        let mut doc = Document::new(None);
        doc.push(Block::Paragraph(LONG_PARAGRAPH.to_owned()));
        let out = HumanRenderer::with_width(&color_off(), 40).render(&doc);

        let lines: Vec<&str> = out.lines().collect();
        assert!(
            lines.len() > 1,
            "long paragraph must wrap into multiple lines; got:\n{out}"
        );
        for line in &lines {
            assert!(
                line.chars().count() <= 40,
                "wrapped line exceeds width 40: `{line}` ({} chars)",
                line.chars().count()
            );
        }

        // Concatenating the wrapped words must reproduce the original words.
        let rewrapped_words: Vec<&str> = lines.iter().flat_map(|l| l.split_whitespace()).collect();
        let original_words: Vec<&str> = LONG_PARAGRAPH.split_whitespace().collect();
        assert_eq!(
            rewrapped_words, original_words,
            "wrapping must not drop or reorder words"
        );
    }

    #[test]
    fn default_constructor_does_not_wrap_paragraph() {
        let mut doc = Document::new(None);
        doc.push(Block::Paragraph(LONG_PARAGRAPH.to_owned()));
        let out = HumanRenderer::new(&color_off()).render(&doc);

        // The gate: with no width configured, the paragraph is emitted
        // on exactly one line, matching pre-wrapping behaviour exactly.
        let expected = format!("{LONG_PARAGRAPH}\n");
        assert_eq!(
            out, expected,
            "default renderer must not wrap; output must be byte-identical \
             to the unwrapped single-line paragraph"
        );
    }

    #[test]
    fn with_width_preserves_embedded_newline_as_paragraph_break() {
        let mut doc = Document::new(None);
        doc.push(Block::Paragraph("first paragraph\nsecond paragraph".to_owned()));
        let out = HumanRenderer::with_width(&color_off(), 40).render(&doc);

        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines,
            vec!["first paragraph", "second paragraph"],
            "embedded newline must remain a paragraph break, not be merged \
             into the greedy word-wrap; got:\n{out:?}"
        );
    }

    // ------------------------------------------------------------------
    // Diff
    // ------------------------------------------------------------------

    #[test]
    fn diff_added_lines_are_green_removed_red() {
        let mut doc = Document::new(None);
        doc.push(Block::Diff {
            hunks: vec![
                DiffLine::Added("new line".to_owned()),
                DiffLine::Removed("old line".to_owned()),
                DiffLine::Context("ctx".to_owned()),
            ],
        });
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[32m+new line"), "added line must be green");
        assert!(out.contains("\x1b[31m-old line"), "removed line must be red");
        assert!(out.contains(" ctx"), "context line must have space prefix");
    }

    // ------------------------------------------------------------------
    // Markdown
    // ------------------------------------------------------------------

    #[test]
    fn markdown_block_renders_headings() {
        let mut doc = Document::new(None);
        doc.push(Block::Markdown("# Hello\n- item".to_owned()));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("\x1b[1m"), "markdown heading must be bold");
        assert!(out.contains("  - item"));
    }

    // ------------------------------------------------------------------
    // Empty
    // ------------------------------------------------------------------

    #[test]
    fn empty_renders_dim_none_placeholder() {
        let mut doc = Document::new(None);
        doc.push(Block::Empty("no open questions".to_owned()));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("no open questions"));
        // placeholder is rendered in dim
        assert!(out.contains("\x1b[2;90m") || out.contains("\x1b[2m"), "empty must be muted");
    }

    // ------------------------------------------------------------------
    // Gutter
    // ------------------------------------------------------------------

    #[test]
    fn gutter_active_state_emits_glyph_and_green() {
        let mut doc = Document::new(Some("Topic".to_owned()));
        doc.accent = Some(Field::State(TopicState::Active));
        doc.push(Block::Paragraph("body".to_owned()));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(out.contains("▏"), "gutter glyph must appear when accent is set");
        assert!(out.contains("\x1b[32m"), "active accent must be green");
    }

    #[test]
    fn gutter_absent_when_no_accent() {
        let mut doc = Document::new(Some("Topic".to_owned()));
        doc.push(Block::Paragraph("body".to_owned()));
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(!out.contains("▏"), "gutter must not appear when accent is None");
    }

    // ------------------------------------------------------------------
    // Colour-disabled
    // ------------------------------------------------------------------

    #[test]
    fn colour_disabled_emits_no_escape_bytes() {
        let mut doc = Document::new(Some("Title".to_owned()));
        doc.accent = Some(Field::State(TopicState::Active));
        doc.push(Block::KeyValues(vec![
            ("state".to_owned(), Field::State(TopicState::Active)),
            ("count".to_owned(), Field::Count(3)),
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
        let out = HumanRenderer::new(&color_off()).render(&doc);
        assert!(
            !out.contains('\x1b'),
            "no ANSI escapes with colour disabled; got: {out:?}"
        );
        // Plain layout must still be intact
        assert!(out.contains("Title"));
        assert!(out.contains("state:"));
        assert!(out.contains("▏"), "plain gutter glyph still rendered when disabled");
    }

    // ------------------------------------------------------------------
    // truncate_cell
    // ------------------------------------------------------------------

    #[test]
    fn truncate_cell_leaves_short_strings_untouched() {
        assert_eq!(truncate_cell("short", 10), "short");
    }

    #[test]
    fn truncate_cell_leaves_exact_length_untouched() {
        assert_eq!(truncate_cell("exactly10!", 10), "exactly10!");
    }

    #[test]
    fn truncate_cell_appends_ascii_ellipsis_not_unicode() {
        let out = truncate_cell("this is a very long prompt string", 10);
        assert_eq!(out, "this is...");
        assert!(out.contains("..."), "must use ASCII three-period ellipsis");
        assert!(!out.contains('…'), "must never use the Unicode ellipsis glyph");
    }

    #[test]
    fn truncate_cell_is_utf8_safe() {
        // Multi-byte characters must not be split mid-codepoint.
        let out = truncate_cell("日本語のプロンプトです", 5);
        assert_eq!(out.chars().count(), 5);
        assert!(out.ends_with("..."));
    }

    #[test]
    fn truncate_cell_degrades_gracefully_when_cap_leaves_no_room_for_ellipsis() {
        assert_eq!(truncate_cell("abcdef", 3), "abc");
        assert_eq!(truncate_cell("abcdef", 0), "");
    }
}
