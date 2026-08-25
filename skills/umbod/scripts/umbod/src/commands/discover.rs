//! `umbod discover` — project-root discovery under a directory (STUB).
//!
//! Wires the CLI surface (`Command::Discover`) through to a placeholder
//! render so the crate compiles end-to-end. The real implementation —
//! walking `path` (recursively when `--recursive` is set) for
//! candidate umbod project roots and, behind `--confirm`, registering
//! them — lands in a later leaf.

use std::path::PathBuf;

use anyhow::Result;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Severity};
use crate::ux::render::emit_view;

/// Handle `umbod discover`. Stub: renders a "not yet implemented"
/// callout in every output mode and always exits 0.
///
/// Parameters mirror `Command::Discover`'s fields one-to-one so the
/// eventual implementation only needs to fill in the body.
///
/// # Errors
///
/// Currently infallible; returns whatever [`emit_view`] returns.
pub fn run(
    path: PathBuf,
    recursive: bool,
    confirm: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // STUB: no discovery walk yet; the args are accepted so the CLI
    // surface and dispatch wiring are exercised end-to-end.
    let _ = (path, recursive, confirm);

    let doc = || {
        let mut doc = Document::new(Some("umbod discover".to_owned()));
        doc.push(Block::Callout {
            severity: Severity::Info,
            text: "not yet implemented: discover".to_owned(),
        });
        doc
    };

    emit_view(&(), doc, mode, color, &mut std::io::stdout())
}
