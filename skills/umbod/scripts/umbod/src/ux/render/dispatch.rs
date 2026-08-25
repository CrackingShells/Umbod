//! `emit_view` — single view→mode→writer dispatch helper.
//!
//! Every command that offers `--format {human,json,llm}` (or the legacy
//! `--json` alias) used to hand-roll the same 3-way `match mode { ... }`
//! block: JSON via a hand-rolled `serde_json::to_string_pretty(..)
//! .unwrap_or_else(|_| "{}")`, human via [`HumanRenderer`], LLM via
//! [`LlmRenderer`]. That block was copy-pasted at every call site
//! (`umbod repair`, `umbod validate`, …), so a schema or formatting
//! change had to be applied N times in lock-step.
//!
//! [`emit_view`] is the one place that dispatch now lives. It takes the
//! typed view (for JSON), a lazily-built [`Document`] (for human/LLM —
//! built lazily so JSON mode never pays for constructing it), the
//! resolved [`OutputMode`], the [`ColorConfig`], and the writer.
//!
//! ## Byte-for-byte contract
//!
//! This helper replicates the exact `write!`/`writeln!` shape of the
//! call sites it replaces:
//!
//! - `Json` → the pretty-printed JSON string followed by a single
//!   trailing newline (`writeln!`), matching the previous
//!   `writeln!(out, "{}", serde_json::to_string_pretty(&view)...)`.
//! - `Human` / `Llm` → the rendered [`Document`] written verbatim with
//!   no extra trailing newline (`write!`), matching the previous
//!   `write!(out, "{rendered}")`.
//!
//! JSON serialisation goes through [`JsonRenderer::read_pretty`] — the
//! canonical read-command JSON entry point — instead of a hand-rolled
//! `serde_json::to_string_pretty(..).unwrap_or_else(|_| "{}")` fallback.

use std::io::Write;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::Document;
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::json::JsonRenderer;
use crate::ux::render::llm::LlmRenderer;

/// Dispatch a typed `view` to `out` according to `mode`.
///
/// `doc` is a closure building the presentation [`Document`] on demand —
/// it is only invoked for `Human` and `Llm` modes, so `Json` mode never
/// pays for building a `Document` it will not render.
///
/// # Errors
///
/// Returns an error if JSON serialisation of `view` fails (see
/// [`JsonRenderer::read_pretty`]) or if writing to `out` fails.
pub(crate) fn emit_view<V: Serialize>(
    view: &V,
    doc: impl FnOnce() -> Document,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut impl Write,
) -> Result<()> {
    match mode {
        OutputMode::Json => {
            writeln!(out, "{}", JsonRenderer::read_pretty(view)?)?;
        }
        OutputMode::Human => {
            let rendered = HumanRenderer::new(color).render(&doc());
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            let rendered = LlmRenderer::new().render(&doc());
            write!(out, "{rendered}")?;
        }
    }
    Ok(())
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::render::doc::{Block, Severity};
    use serde::Serialize;
    use serde_json::json;

    #[derive(Debug, Clone, Serialize)]
    struct DummyView {
        topic: String,
        count: u32,
    }

    fn dummy_view() -> DummyView {
        DummyView {
            topic: "alpha".to_owned(),
            count: 2,
        }
    }

    fn dummy_doc() -> Document {
        let mut doc = Document::new(Some("umbod dummy alpha".to_owned()));
        doc.push(Block::Callout {
            severity: Severity::Ok,
            text: "dummy ok".to_owned(),
        });
        doc
    }

    /// `Json` mode must emit `JsonRenderer::read_pretty` bytes followed by
    /// exactly one trailing newline (matching the previous `writeln!`
    /// call sites), and must not build the `Document` at all.
    #[test]
    fn json_mode_matches_read_pretty_plus_trailing_newline() {
        let view = dummy_view();
        let color = ColorConfig::disabled();
        let mut out = Vec::new();
        let doc_built = std::cell::Cell::new(false);

        emit_view(
            &view,
            || {
                doc_built.set(true);
                dummy_doc()
            },
            OutputMode::Json,
            &color,
            &mut out,
        )
        .expect("emit_view must succeed");

        assert!(!doc_built.get(), "Json mode must not build the Document");

        let expected = format!("{}\n", JsonRenderer::read_pretty(&view).unwrap());
        assert_eq!(String::from_utf8(out).unwrap(), expected);

        // Sanity: the serialised payload is the expected shape.
        let parsed: serde_json::Value = serde_json::from_str(
            JsonRenderer::read_pretty(&view).unwrap().as_str(),
        )
        .unwrap();
        assert_eq!(parsed, json!({ "topic": "alpha", "count": 2 }));
    }

    /// `Human` mode must emit exactly the bytes `HumanRenderer` produces
    /// for the `Document`, with no extra trailing newline appended by
    /// `emit_view` itself (matching the previous `write!(out,
    /// "{rendered}")` call sites).
    #[test]
    fn human_mode_matches_human_renderer_bytes() {
        let view = dummy_view();
        let color = ColorConfig::disabled();
        let mut out = Vec::new();

        emit_view(&view, dummy_doc, OutputMode::Human, &color, &mut out)
            .expect("emit_view must succeed");

        let expected = HumanRenderer::new(&color).render(&dummy_doc());
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }

    /// `Llm` mode must emit exactly the bytes `LlmRenderer` produces for
    /// the `Document`, with no extra trailing newline appended by
    /// `emit_view` itself.
    #[test]
    fn llm_mode_matches_llm_renderer_bytes() {
        let view = dummy_view();
        let color = ColorConfig::disabled();
        let mut out = Vec::new();

        emit_view(&view, dummy_doc, OutputMode::Llm, &color, &mut out)
            .expect("emit_view must succeed");

        let expected = LlmRenderer::new().render(&dummy_doc());
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }
}
