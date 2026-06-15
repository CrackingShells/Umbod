//! Minimal CommonMark→ANSI renderer for embedded markdown bodies.
//!
//! `render_markdown` handles a deliberately small subset of CommonMark so
//! that HANDOFF/WORKLOG/INTENT bodies authored by humans are scannable in
//! the terminal without pulling in a heavy dependency (`termimad` is
//! listed as a fallback in the design doc but not used here).
//!
//! ## Supported subset
//!
//! | Source pattern | Output |
//! |---|---|
//! | ATX headings (`#`..`###`) | bold text; leading `#` markers stripped |
//! | Unordered list items (`- ` / `* `) | `l.indent` + bare `-` marker |
//! | Bold `**x**` / `__x__` | bold |
//! | Inline code `` `x` `` | dim |
//! | Fenced code blocks (` ``` `) | interior lines dim, fence lines dropped |
//!
//! Everything else passes through verbatim (structural normalisation only).
//!
//! ## Colour-disabled path
//!
//! When [`ColorConfig::enabled`] is `false`, no ANSI escape bytes are
//! emitted; the function still performs structural normalisation (ATX
//! heading `#` stripping, list marker normalisation, fence-line removal)
//! so the text is clean plain text for piped or `--no-color` contexts.

use crate::ux::color::ColorConfig;

/// Render `src` (a CommonMark-subset markdown string) to a terminal-legible
/// string.
///
/// When `color.enabled()` is `true` the output contains ANSI SGR sequences
/// per the wkas canon (bold headings, dim code spans, dim fenced blocks).
/// When disabled, only structural normalisation is applied — no escape bytes
/// are emitted.
///
/// The rendered string always ends with a newline if `src` is non-empty.
#[must_use]
pub fn render_markdown(src: &str, color: &ColorConfig) -> String {
    let mut out = String::with_capacity(src.len() + 32);
    let mut in_fence = false;

    for raw_line in src.lines() {
        let line = raw_line;

        // --- Fenced code block toggle ---
        if line.trim_start().starts_with("```") {
            // Drop the fence line itself; toggle in-fence state.
            in_fence = !in_fence;
            continue;
        }

        if in_fence {
            // Interior fence lines → dim when colour is on.
            out.push_str(&style_dim(line, color));
            out.push('\n');
            continue;
        }

        // --- ATX headings (#, ##, ###) ---
        if let Some(heading_text) = strip_atx_heading(line) {
            out.push_str(&style_bold(heading_text, color));
            out.push('\n');
            continue;
        }

        // --- Unordered list items (- or *) ---
        if let Some(item_text) = strip_list_marker(line) {
            // l.indent = 2 spaces
            out.push_str("  - ");
            out.push_str(&render_inline(item_text, color));
            out.push('\n');
            continue;
        }

        // --- Normal paragraph line (inline markup pass) ---
        out.push_str(&render_inline(line, color));
        out.push('\n');
    }

    out
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Strip an ATX heading prefix and return the heading text, or `None` when
/// the line is not a heading. Handles levels 1–3 (matching the spec subset).
fn strip_atx_heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    // Must have at least one `#` and the next char must be a space (or end).
    let stripped = line.len() - rest.len();
    if stripped == 0 || stripped > 3 {
        return None;
    }
    // There must be a space (or the rest is empty) after the `#` sequence.
    let text = rest.strip_prefix(' ').unwrap_or(rest);
    if rest.is_empty() || rest.starts_with(' ') {
        Some(text.trim())
    } else {
        None
    }
}

/// Strip a leading unordered list marker (`- ` or `* `) from `line`, handling
/// optional leading whitespace. Returns the item text, or `None` if not a
/// list item.
fn strip_list_marker(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    // EXPLICIT: Both `- ` and `* ` are accepted; `+ ` is not in our subset.
    if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        Some(rest)
    } else {
        None
    }
}

/// Apply inline markup transformations to a single line:
/// - `**text**` and `__text__` → bold
/// - `` `text` `` → dim
///
/// Transformations are applied left-to-right; nesting is not supported.
fn render_inline(line: &str, color: &ColorConfig) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    // BORROW: We need an owned `String` to accumulate the output of each
    // transformed span; we convert via `.collect()` where needed.
    let bytes = line.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // Try bold: **...** (two asterisks)
        if bytes[i] == b'*'
            && bytes.get(i + 1) == Some(&b'*')
            && bytes.get(i + 2).is_some()
        {
            if let Some(end) = find_closing(bytes, i + 2, b"**") {
                let inner = &line[i + 2..end];
                out.push_str(&style_bold(inner, color));
                i = end + 2;
                continue;
            }
        }

        // Try bold: __...__ (two underscores)
        if bytes[i] == b'_'
            && bytes.get(i + 1) == Some(&b'_')
            && bytes.get(i + 2).is_some()
        {
            if let Some(end) = find_closing(bytes, i + 2, b"__") {
                let inner = &line[i + 2..end];
                out.push_str(&style_bold(inner, color));
                i = end + 2;
                continue;
            }
        }

        // Try inline code: `...`
        if bytes[i] == b'`' && bytes.get(i + 1).is_some() {
            if let Some(end) = find_closing(bytes, i + 1, b"`") {
                let inner = &line[i + 1..end];
                out.push_str(&style_dim(inner, color));
                i = end + 1;
                continue;
            }
        }

        // Verbatim byte
        // SAFETY: `bytes[i]` is always a valid UTF-8 sequence start because
        // we only advance `i` by a known-valid span length.
        out.push(line[i..].chars().next().unwrap_or('\0'));
        // Advance by char byte-width, not just 1, to stay aligned.
        let ch = line[i..].chars().next().unwrap_or('\0');
        i += ch.len_utf8();
    }

    out
}

/// Find the next occurrence of `needle` in `bytes` starting at `from`.
/// Returns the byte index where `needle` starts, or `None`.
fn find_closing(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let needle_len = needle.len();
    if from + needle_len > bytes.len() {
        return None;
    }
    (from..=(bytes.len() - needle_len)).find(|&i| bytes[i..i + needle_len] == *needle)
}

/// Wrap `text` in bold SGR (SGR `1`) when colour is enabled.
fn style_bold(text: &str, color: &ColorConfig) -> String {
    if color.enabled() {
        format!("\x1b[1m{text}\x1b[0m")
    } else {
        // BORROW: return an owned `String` so the return type is uniform.
        text.to_owned()
    }
}

/// Wrap `text` in dim SGR (SGR `2`) when colour is enabled.
fn style_dim(text: &str, color: &ColorConfig) -> String {
    if color.enabled() {
        format!("\x1b[2m{text}\x1b[0m")
    } else {
        // BORROW: return an owned `String` so the return type is uniform.
        text.to_owned()
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::ColorConfig;

    fn color_on() -> ColorConfig {
        // EXPLICIT: `detect_for_writer(false, true)` forces colour on even
        // in the test harness where stdout is not a TTY.
        crate::ux::color::detect_for_writer(false, true)
    }

    fn color_off() -> ColorConfig {
        ColorConfig::disabled()
    }

    // -----------------------------------------------------------------------
    // Heading rendering
    // -----------------------------------------------------------------------

    #[test]
    fn h1_renders_bold_text_without_hashes() {
        let out = render_markdown("# My Heading", &color_on());
        assert!(out.contains("\x1b[1m"), "expected bold escape in h1");
        assert!(!out.contains('#'), "heading hashes must be stripped");
        assert!(out.contains("My Heading"), "heading text must be present");
    }

    #[test]
    fn h2_renders_bold() {
        let out = render_markdown("## Section title", &color_on());
        assert!(out.contains("\x1b[1m"), "expected bold escape in h2");
        assert!(out.contains("Section title"));
    }

    #[test]
    fn h3_renders_bold() {
        let out = render_markdown("### Sub", &color_on());
        assert!(out.contains("\x1b[1m"));
        assert!(out.contains("Sub"));
    }

    // -----------------------------------------------------------------------
    // List items
    // -----------------------------------------------------------------------

    #[test]
    fn dash_list_item_gets_indent_and_marker() {
        let out = render_markdown("- item one", &color_on());
        assert!(out.contains("  - item one"), "list item must have l.indent + marker");
    }

    #[test]
    fn star_list_item_normalised_to_dash() {
        let out = render_markdown("* item two", &color_on());
        assert!(out.contains("  - item two"));
    }

    // -----------------------------------------------------------------------
    // Bold inline
    // -----------------------------------------------------------------------

    #[test]
    fn double_asterisk_bold_renders_sgr_bold() {
        let out = render_markdown("text **bold** more", &color_on());
        assert!(out.contains("\x1b[1mbold\x1b[0m"));
        assert!(out.contains("text "));
        assert!(out.contains(" more"));
    }

    #[test]
    fn double_underscore_bold_renders_sgr_bold() {
        let out = render_markdown("text __bold__ more", &color_on());
        assert!(out.contains("\x1b[1mbold\x1b[0m"));
    }

    // -----------------------------------------------------------------------
    // Inline code
    // -----------------------------------------------------------------------

    #[test]
    fn inline_code_renders_dim() {
        let out = render_markdown("run `cargo test` now", &color_on());
        assert!(out.contains("\x1b[2mcargo test\x1b[0m"));
    }

    // -----------------------------------------------------------------------
    // Fenced code block
    // -----------------------------------------------------------------------

    #[test]
    fn fenced_block_drops_fences_and_dims_interior() {
        let src = "intro\n```\nlet x = 1;\n```\noutro";
        let out = render_markdown(src, &color_on());
        assert!(!out.contains("```"), "fence lines must be dropped");
        assert!(out.contains("\x1b[2mlet x = 1;\x1b[0m"), "interior must be dim");
        assert!(out.contains("intro"));
        assert!(out.contains("outro"));
    }

    // -----------------------------------------------------------------------
    // Colour-disabled path
    // -----------------------------------------------------------------------

    #[test]
    fn colour_disabled_emits_no_escape_bytes() {
        let src = "# Heading\n- item\n**bold** `code`\n```\nfenced\n```";
        let out = render_markdown(src, &color_off());
        assert!(
            !out.contains('\x1b'),
            "no ANSI escapes when colour is disabled; got: {out:?}"
        );
    }

    #[test]
    fn colour_disabled_still_strips_heading_hashes() {
        let out = render_markdown("# Title", &color_off());
        assert!(!out.contains('#'));
        assert!(out.contains("Title"));
    }

    #[test]
    fn colour_disabled_still_normalises_list_marker() {
        let out = render_markdown("- thing", &color_off());
        assert!(out.contains("  - thing"));
    }
}
