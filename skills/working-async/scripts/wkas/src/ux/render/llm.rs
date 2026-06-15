//! Terse, uncoloured LLM renderer for [`Document`] values.
//!
//! Placeholder — implemented in the `renderers` sweep node, Step 3.

use crate::ux::render::doc::Document;

/// Renders a [`Document`] to terse, deterministic, token-efficient text
/// for agent / LLM consumption.
pub struct LlmRenderer;

impl LlmRenderer {
    /// Create a new `LlmRenderer`.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Render `doc` to uncoloured flat `key: value` text.
    #[must_use]
    pub fn render(&self, _doc: &Document) -> String {
        String::new()
    }
}

impl Default for LlmRenderer {
    fn default() -> Self {
        Self::new()
    }
}
