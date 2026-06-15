//! Cross-cutting UX helpers shared by every `wkas` subcommand.
//!
//! Submodules:
//!
//! - [`color`]: terminal-aware ANSI styling with `NO_COLOR`,
//!   `--no-color`, isatty, and `LS_COLORS` honoured.
//! - [`symbols`]: the canonical glyph set (`✓ ✗ ⚠ → ⏸ 🔒`) used by
//!   summaries, dashboards, and error formatting.
//! - [`json`]: shared response envelope helpers for the `--json` mode
//!   surfaced by every read command and every mutating-command success
//!   summary.
//! - [`error`]: the [`error::WkasError`] taxonomy that `main.rs`
//!   formats to stderr with stable error codes and exit codes.
//! - [`render`]: the render-from-model foundation — [`render::Document`],
//!   [`render::Block`], [`render::Field`] and per-format renderers.

pub mod color;
pub mod error;
pub mod json;
pub mod render;
pub mod symbols;
