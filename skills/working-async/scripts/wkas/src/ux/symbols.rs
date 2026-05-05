//! Canonical glyph set used by every `wkas` renderer.
//!
//! Centralising the symbol vocabulary keeps the human-readable output
//! visually consistent across handlers and gives tests a single source
//! of truth to assert against. The glyphs themselves are plain Unicode
//! and carry no ANSI styling — colour is layered on top by
//! [`crate::ux::color`].

/// Success marker — used as the leading glyph on every mutating-command
/// success summary.
pub const OK: &str = "✓";

/// Failure marker — used in error context lines and the stall column of
/// `wkas status` when a topic has crossed its threshold.
pub const BAD: &str = "✗";

/// Warning marker — used by `wkas status` when a topic's stall counter
/// is one cycle short of its threshold.
pub const WARN: &str = "⚠";

/// Arrow glyph — used between source and destination states in
/// state-change summaries.
pub const ARROW: &str = "→";

/// Pause glyph — surfaced by `wkas status` for `Paused` topics.
pub const PAUSE: &str = "⏸";

/// Lock glyph — surfaced by `wkas status` for `Closed` topics and any
/// other refused-on-intent state.
pub const LOCK: &str = "🔒";
