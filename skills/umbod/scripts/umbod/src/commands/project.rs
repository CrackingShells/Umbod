//! `umbod project` — cross-project registry management (STUB).
//!
//! Wires the CLI surface (`Command::Project`) through to a placeholder
//! render so the crate compiles end-to-end. The real implementation —
//! reading/mutating [`crate::config::ProjectRegistry`] for the list,
//! show, `--add`, `--remove`, `--rename`, and `--reassign` modes —
//! lands in a later leaf.

use std::path::PathBuf;

use anyhow::Result;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Severity};
use crate::ux::render::emit_view;

/// Handle `umbod project`. Stub: renders a "not yet implemented"
/// callout in every output mode and always exits 0.
///
/// Parameters mirror `Command::Project`'s fields one-to-one so the
/// eventual implementation only needs to fill in the body:
/// - `name`: optional positional — list (absent) or show (present).
/// - `add` / `remove` / `rename` / `reassign`: mutually-exclusive
///   mutating modes (enforced by clap's `project_mode` group).
/// - `confirm`: acknowledgement gate for mutating modes.
///
/// # Errors
///
/// Currently infallible; returns whatever [`emit_view`] returns.
pub fn run(
    name: Option<String>,
    add: Option<PathBuf>,
    remove: bool,
    rename: Option<String>,
    reassign: Option<PathBuf>,
    confirm: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // STUB: no mode-specific behaviour yet; the args are accepted so
    // the CLI surface and dispatch wiring are exercised end-to-end.
    let _ = (name, add, remove, rename, reassign, confirm);

    let doc = || {
        let mut doc = Document::new(Some("umbod project".to_owned()));
        doc.push(Block::Callout {
            severity: Severity::Info,
            text: "not yet implemented: project".to_owned(),
        });
        doc
    };

    emit_view(&(), doc, mode, color, &mut std::io::stdout())
}
