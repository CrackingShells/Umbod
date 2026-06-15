//! Canon ANSI renderer for [`Document`] values.
//!
//! Placeholder — implemented in the `renderers` sweep node, Step 2.

use crate::ux::render::doc::Document;
use crate::ux::color::ColorConfig;

/// Renders a [`Document`] to canon-compliant human ANSI output.
pub struct HumanRenderer<'a> {
    /// Colour configuration threading the `--no-color` / TTY decision.
    pub color: &'a ColorConfig,
}

impl<'a> HumanRenderer<'a> {
    /// Create a new renderer with the given colour configuration.
    #[must_use]
    pub fn new(color: &'a ColorConfig) -> Self {
        Self { color }
    }

    /// Render `doc` to a terminal-legible ANSI string.
    #[must_use]
    pub fn render(&self, _doc: &Document) -> String {
        String::new()
    }
}
