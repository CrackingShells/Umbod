//! Cross-cutting UX helpers shared by every `umbod` subcommand.
//!
//! Submodules:
//!
//! - [`color`]: terminal-aware ANSI styling with `NO_COLOR`,
//!   `--no-color`, isatty, and `LS_COLORS` honoured.
//! - [`json`]: shared response envelope helpers for the `--json` mode
//!   surfaced by every read command and every mutating-command success
//!   summary.
//! - [`error`]: the [`error::UmbodError`] taxonomy that `main.rs`
//!   formats to stderr with stable error codes and exit codes.
//! - [`render`]: the render-from-model foundation — [`render::Document`],
//!   [`render::Block`], [`render::Field`] and per-format renderers.
//! - [`text`]: shared text-formatting helpers (currently just
//!   ellipsis truncation) used by both [`render::human`]'s table
//!   renderer and [`json`]'s mutation-summary composition, kept in one
//!   place so the canon's truncation rule has exactly one
//!   implementation.
//! - [`progress`]: [`progress::ProgressLine`], a live stderr-only
//!   progress line for long-running scans (currently `umbod discover
//!   --recursive`), erased before the final result prints.

pub mod color;
pub mod error;
pub mod json;
pub mod progress;
pub mod render;
pub(crate) mod text;
