//! `umbod project` — cross-project registry management (STUB `run`).
//!
//! Wires the CLI surface (`Command::Project`) through to a placeholder
//! render so the crate compiles end-to-end. This step adds the typed
//! presentation model ([`ProjectView`] / [`ProjectOp`]) that the real
//! `run` implementation (reading/mutating
//! [`crate::config::ProjectRegistry`] for the list, show, `--add`,
//! `--remove`, `--rename`, and `--reassign` modes) will build and emit
//! in a later step; `run` itself is still the "not yet implemented"
//! stub.

use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::emit_view;

// ---------------------------------------------------------------------------
// Typed view — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// Which `umbod project` mode produced a given [`ProjectView`].
///
/// Mirrors the mutually-exclusive `project_mode` clap group one-to-one,
/// plus the two non-mutating read modes (`List`, `Show`).
// EXHAUSTIVE: the operation set is fixed by the CLI surface
// (`Command::Project`'s fields); a new operation is a deliberate CLI
// change, not a forward-compat extension point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectOp {
    /// No name given: enumerate every registered project.
    List,
    /// A name given, no mutating flag: show one project's detail.
    Show,
    /// `--add PATH`: register a new project.
    Add,
    /// `--remove`: unregister a project.
    Remove,
    /// `--rename NEW`: rename a registered project.
    Rename,
    /// `--reassign PATH`: repoint a registered project's path.
    Reassign,
}

/// One registry row, as surfaced to the renderer / JSON output.
///
/// `path` is a `String` (rather than [`std::path::PathBuf`]) so the
/// JSON envelope round-trips through `serde_json` without a
/// platform-dependent lossy path encoding; the human/LLM renderers
/// re-wrap it in [`Field::Path`] where a filesystem-typed field is
/// wanted.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectEntryView {
    /// Registered project name.
    pub name: String,
    /// Registered (absolutized) filesystem path.
    pub path: String,
}

/// Top-level `umbod project` JSON envelope and human/LLM rendering
/// source — the "render-from-model" single source of truth for this
/// command, mirroring [`crate::commands::pi::repair::RepairView`]'s
/// shape.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectView {
    /// Which mode produced this view.
    pub op: ProjectOp,
    /// `true` iff a mutating `op` was NOT applied (preview only).
    /// Always `true` for the non-mutating `List` / `Show` ops.
    pub dry_run: bool,
    /// The primary name argument (`NAME`, or the mutation target for
    /// `Remove` / `Rename`'s old name / `Reassign`). `None` for `List`.
    pub name: Option<String>,
    /// `Rename`'s new name. `None` for every other op.
    pub new_name: Option<String>,
    /// The path argument or result (`Add`'s / `Reassign`'s target
    /// path, or `Show`'s single entry's path). `None` for `List`,
    /// `Remove`, and `Rename`.
    pub path: Option<String>,
    /// Registry rows: every entry for `List`, the single named entry
    /// for `Show`, empty for every mutating op.
    pub entries: Vec<ProjectEntryView>,
}

impl ProjectView {
    /// Derive the presentation [`Document`] for human/LLM rendering.
    ///
    /// Branches on `self.dry_run` only to pick the verb / [`Severity`]
    /// tense (pending vs applied); the block *structure* is identical
    /// either way, per op.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(Some("umbod project".to_owned()));

        match self.op {
            ProjectOp::List => {
                doc.push(Block::Callout {
                    severity: Severity::Info,
                    text: format!("{} registered project(s)", self.entries.len()),
                });
                if self.entries.is_empty() {
                    doc.push(Block::Empty("no registered projects".to_owned()));
                } else {
                    doc.push(Block::Table {
                        headers: vec!["name".to_owned(), "path".to_owned()],
                        rows: self
                            .entries
                            .iter()
                            .map(|e| {
                                vec![
                                    Field::Id(e.name.clone()),
                                    Field::Path(PathBuf::from(&e.path)),
                                ]
                            })
                            .collect(),
                        max_col_width: None,
                    });
                }
            }
            ProjectOp::Show => {
                let name = self.name.clone().unwrap_or_default();
                doc.push(Block::Callout {
                    severity: Severity::Info,
                    text: format!("project `{name}`"),
                });
                if let Some(entry) = self.entries.first() {
                    doc.push(Block::KeyValues(vec![
                        ("name".to_owned(), Field::Id(entry.name.clone())),
                        (
                            "path".to_owned(),
                            Field::Path(PathBuf::from(&entry.path)),
                        ),
                    ]));
                } else {
                    doc.push(Block::Empty(format!("no project named `{name}`")));
                }
            }
            ProjectOp::Add => {
                let name = self.name.clone().unwrap_or_default();
                let path = self.path.clone().unwrap_or_default();
                let verb = if self.dry_run { "would add" } else { "added" };
                let severity = if self.dry_run { Severity::Warn } else { Severity::Ok };
                doc.push(Block::Callout {
                    severity,
                    text: format!("{verb} `{name}` \u{2192} `{path}`"),
                });
                doc.push(Block::KeyValues(vec![
                    ("name".to_owned(), Field::Id(name)),
                    ("path".to_owned(), Field::Path(PathBuf::from(path))),
                ]));
            }
            ProjectOp::Remove => {
                let name = self.name.clone().unwrap_or_default();
                let verb = if self.dry_run { "would remove" } else { "removed" };
                let severity = if self.dry_run { Severity::Warn } else { Severity::Ok };
                doc.push(Block::Callout {
                    severity,
                    text: format!("{verb} `{name}`"),
                });
                let mut kvs = vec![("name".to_owned(), Field::Id(name))];
                if let Some(path) = self.path.clone() {
                    kvs.push(("path".to_owned(), Field::Path(PathBuf::from(path))));
                }
                doc.push(Block::KeyValues(kvs));
            }
            ProjectOp::Rename => {
                let old = self.name.clone().unwrap_or_default();
                let new = self.new_name.clone().unwrap_or_default();
                let verb = if self.dry_run { "would rename" } else { "renamed" };
                let severity = if self.dry_run { Severity::Warn } else { Severity::Ok };
                doc.push(Block::Callout {
                    severity,
                    text: format!("{verb} `{old}` \u{2192} `{new}`"),
                });
                doc.push(Block::KeyValues(vec![
                    ("from".to_owned(), Field::Id(old)),
                    ("to".to_owned(), Field::Id(new)),
                ]));
            }
            ProjectOp::Reassign => {
                let name = self.name.clone().unwrap_or_default();
                let path = self.path.clone().unwrap_or_default();
                let verb = if self.dry_run {
                    "would reassign"
                } else {
                    "reassigned"
                };
                let severity = if self.dry_run { Severity::Warn } else { Severity::Ok };
                doc.push(Block::Callout {
                    severity,
                    text: format!("{verb} `{name}` \u{2192} `{path}`"),
                });
                doc.push(Block::KeyValues(vec![
                    ("name".to_owned(), Field::Id(name)),
                    ("path".to_owned(), Field::Path(PathBuf::from(path))),
                ]));
            }
        }

        doc
    }
}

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

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::render::doc::RETIRED_GLYPHS;
    use crate::ux::render::human::HumanRenderer;
    use crate::ux::render::llm::LlmRenderer;

    fn entry(name: &str, path: &str) -> ProjectEntryView {
        ProjectEntryView {
            name: name.to_owned(),
            path: path.to_owned(),
        }
    }

    fn assert_no_retired_glyphs(doc: &Document) {
        let color = ColorConfig::disabled();
        let human = HumanRenderer::new(&color).render(doc);
        let llm = LlmRenderer::new().render(doc);
        for &glyph in RETIRED_GLYPHS {
            assert!(
                !human.contains(glyph),
                "retired glyph `{glyph}` must not appear in human output: {human}"
            );
            assert!(
                !llm.contains(glyph),
                "retired glyph `{glyph}` must not appear in llm output: {llm}"
            );
        }
    }

    #[test]
    fn list_view_empty_produces_callout_and_empty_block() {
        let view = ProjectView {
            op: ProjectOp::List,
            dry_run: true,
            name: None,
            new_name: None,
            path: None,
            entries: vec![],
        };
        let doc = view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        assert!(matches!(doc.blocks[1], Block::Empty(_)));
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn list_view_nonempty_produces_table() {
        let view = ProjectView {
            op: ProjectOp::List,
            dry_run: true,
            name: None,
            new_name: None,
            path: None,
            entries: vec![entry("alpha", "/abs/alpha"), entry("beta", "/abs/beta")],
        };
        let doc = view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        match &doc.blocks[1] {
            Block::Table { rows, .. } => assert_eq!(rows.len(), 2),
            other => panic!("expected Table block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn show_view_produces_callout_and_key_values() {
        let view = ProjectView {
            op: ProjectOp::Show,
            dry_run: true,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: None,
            entries: vec![entry("alpha", "/abs/alpha")],
        };
        let doc = view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        assert!(matches!(doc.blocks[1], Block::KeyValues(_)));
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn add_view_dry_run_says_would_add_and_uses_warn() {
        let view = ProjectView {
            op: ProjectOp::Add,
            dry_run: true,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: Some("/abs/alpha".to_owned()),
            entries: vec![],
        };
        let doc = view.to_document();
        match &doc.blocks[0] {
            Block::Callout { severity, text } => {
                assert_eq!(*severity, Severity::Warn);
                assert!(text.contains("would add"), "unexpected text: {text}");
            }
            other => panic!("expected Callout block, got {other:?}"),
        }
        assert!(matches!(doc.blocks[1], Block::KeyValues(_)));
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn add_view_applied_says_added_and_uses_ok() {
        let view = ProjectView {
            op: ProjectOp::Add,
            dry_run: false,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: Some("/abs/alpha".to_owned()),
            entries: vec![],
        };
        let doc = view.to_document();
        match &doc.blocks[0] {
            Block::Callout { severity, text } => {
                assert_eq!(*severity, Severity::Ok);
                assert!(text.contains("added"), "unexpected text: {text}");
                assert!(!text.contains("would"), "applied text must not say 'would': {text}");
            }
            other => panic!("expected Callout block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn remove_rename_reassign_views_produce_expected_block_kinds() {
        let remove_view = ProjectView {
            op: ProjectOp::Remove,
            dry_run: true,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: Some("/abs/alpha".to_owned()),
            entries: vec![],
        };
        let doc = remove_view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        assert!(matches!(doc.blocks[1], Block::KeyValues(_)));
        assert_no_retired_glyphs(&doc);

        let rename_view = ProjectView {
            op: ProjectOp::Rename,
            dry_run: false,
            name: Some("alpha".to_owned()),
            new_name: Some("alpha-renamed".to_owned()),
            path: None,
            entries: vec![],
        };
        let doc = rename_view.to_document();
        match &doc.blocks[0] {
            Block::Callout { text, .. } => {
                assert!(text.contains("alpha") && text.contains("alpha-renamed"));
            }
            other => panic!("expected Callout block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);

        let reassign_view = ProjectView {
            op: ProjectOp::Reassign,
            dry_run: false,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: Some("/abs/alpha-moved".to_owned()),
            entries: vec![],
        };
        let doc = reassign_view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        assert!(matches!(doc.blocks[1], Block::KeyValues(_)));
        assert_no_retired_glyphs(&doc);
    }
}
