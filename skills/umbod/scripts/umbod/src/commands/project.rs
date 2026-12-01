//! `umbod project` — cross-project registry management.
//!
//! Wires the CLI surface (`Command::Project`) through to
//! [`crate::config::ProjectRegistry`] for the list, show, `--add`,
//! `--remove`, `--rename`, and `--reassign` modes. See the module docs
//! on [`crate::config`] for the on-disk shape and load/save semantics
//! this handler drives.

use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use std::time::SystemTime;

use crate::commands::shared::project_summary::{
    summarize_entry, summarize_registry, RegisteredSummary,
};
use crate::config::ProjectRegistry;
use crate::state::TopicState;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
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
    /// Registered (absolutized) filesystem path, exactly as stored.
    pub path: String,
    /// Most urgent effective topic state of this project (kebab-case in
    /// JSON). `None` (JSON `null`, key always present) when the project
    /// is unhealthy or has no topics.
    pub state: Option<TopicState>,
}

/// Build an entry from a shared summary. `path` is the REGISTERED path as
/// stored, never the resolved one.
fn entry_view(reg: RegisteredSummary) -> ProjectEntryView {
    ProjectEntryView {
        name: reg.name,
        path: reg.registered_path.display().to_string(),
        state: reg.summary.state,
    }
}

/// Top-level `umbod project` JSON envelope and human/LLM rendering
/// source — the "render-from-model" single source of truth for this
/// command, mirroring [`crate::commands::list::ListView`]'s shape.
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
                                    Field::StatedId { text: e.name.clone(), state: e.state },
                                    Field::Path(PathBuf::from(&e.path)),
                                ]
                            })
                            .collect(),
                        max_col_width: None,
                    });
                }
                // Trailing hint: health and counts live in `umbod list`.
                doc.push(Block::Paragraph("Health and attention: umbod list".to_owned()));
            }
            ProjectOp::Show => {
                let name = self.name.clone().unwrap_or_default();
                doc.push(Block::Callout {
                    severity: Severity::Info,
                    text: format!("project `{name}`"),
                });
                if let Some(entry) = self.entries.first() {
                    doc.push(Block::KeyValues(vec![
                        (
                            "name".to_owned(),
                            Field::StatedId {
                                text: entry.name.clone(),
                                state: entry.state,
                            },
                        ),
                        (
                            "path".to_owned(),
                            Field::Path(PathBuf::from(&entry.path)),
                        ),
                        (
                            "state".to_owned(),
                            entry
                                .state
                                .map_or_else(|| Field::Plain("-".to_owned()), Field::State),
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

/// Validate a project name against the same alphabet
/// [`crate::matcher::validate_slug`] enforces for topic slugs, but
/// surface a **project-appropriate** error message mapped to
/// [`UmbodError::InvalidArgument`] (exit code 8) instead of letting
/// `validate_slug`'s topic-flavoured wording ("invalid topic slug")
/// leak through to a `project` caller, or a bad name fall through to a
/// generic internal error.
///
/// `validate_slug` is `pub(crate)` and shared with
/// [`crate::config::ProjectRegistry::add`] / `rename` (which call it
/// directly, for the on-disk invariant), so this wrapper is purely a
/// UX shim at the command layer: it re-checks the same alphabet ahead
/// of the registry call to get project-flavoured wording and the
/// right [`UmbodError`] variant on the CLI's first pass, while the
/// registry's own `validate_slug` call remains a defence-in-depth
/// backstop (reachable only if this wrapper is ever bypassed).
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`] wrapped in [`anyhow::Error`]
/// when `name` fails [`crate::matcher::validate_slug`].
fn validate_project_name(name: &str) -> Result<()> {
    if crate::matcher::validate_slug(name).is_err() {
        return Err(UmbodError::InvalidArgument(format!(
            "invalid project name `{name}`: must match ^[a-z][a-z0-9_-]*$ \
             (lowercase letter, then letters / digits / `_` / `-`)"
        ))
        .into());
    }
    Ok(())
}

/// Handle `umbod project`.
///
/// Mode dispatch (clap's `project_mode` group guarantees at most one of
/// `add` / `remove` / `rename` / `reassign` is set):
/// - no mode + no `name` → [`ProjectOp::List`]
/// - no mode + `name` → [`ProjectOp::Show`]
/// - `add` → [`ProjectOp::Add`], `remove` → [`ProjectOp::Remove`],
///   `rename` → [`ProjectOp::Rename`], `reassign` → [`ProjectOp::Reassign`]
///
/// Argument-shape checks (`NAME` required alongside a mutating flag)
/// and [`validate_project_name`] (for `add`'s target / `rename`'s new
/// name) run FIRST, before [`ProjectRegistry::load`] is even called —
/// so a malformed invocation always yields the clean, project-flavoured
/// `E_ARGUMENT` error, never shadowed by an unrelated registry-load
/// failure (e.g. a corrupt on-disk `projects.toml` surfacing as a
/// misleading `E_INTERNAL` TOML-parse error instead).
///
/// `confirm` gates *persistence* only, never *validation*: every
/// mutating op first computes its effect against a scratch
/// [`Clone`] of the loaded registry, via the exact same
/// [`ProjectRegistry`] method (`add` / `remove` / `rename` /
/// `reassign`) the applied path uses. This means a dry-run preview and
/// its eventual `--confirm` always agree: both succeed together (and
/// the preview shows the same absolutized path the apply will store,
/// read back off the scratch clone — never the raw, possibly-relative
/// CLI arg), or both fail with the identical error and exit code. Only
/// when `confirm` is set does the scratch clone replace `registry` and
/// get persisted via [`ProjectRegistry::save`].
///
/// # Errors
///
/// Returns an error if `NAME` is missing alongside a mutating flag, if
/// `name` (`add`) or the new name (`rename`) fails
/// [`validate_project_name`], if the registry cannot be loaded or
/// saved, if a mutating op fails registry-side validation (duplicate
/// name on `add` / `rename`'s new name, missing name on `remove` /
/// `rename`'s old name / `reassign` — surfaced identically whether
/// previewed or applied), if `name` (`show`) is not registered, or if
/// rendering fails.
#[allow(clippy::too_many_arguments)] // CLI surface mirrors `Command::Project`'s fields 1:1.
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
    let dry_run = !confirm;

    // Pure CLI-argument-shape and name-charset validation — deliberately
    // BEFORE `ProjectRegistry::load()` (see the doc comment above).
    if add.is_some() && name.is_none() {
        return Err(UmbodError::InvalidArgument("--add requires NAME".to_owned()).into());
    }
    if remove && name.is_none() {
        return Err(UmbodError::InvalidArgument("--remove requires NAME".to_owned()).into());
    }
    if rename.is_some() && name.is_none() {
        return Err(UmbodError::InvalidArgument("--rename requires NAME".to_owned()).into());
    }
    if reassign.is_some() && name.is_none() {
        return Err(UmbodError::InvalidArgument("--reassign requires NAME".to_owned()).into());
    }
    if add.is_some() {
        validate_project_name(name.as_deref().expect("checked above: --add requires NAME"))?;
    }
    if let Some(new_name) = rename.as_deref() {
        validate_project_name(new_name)?;
    }

    let mut registry = ProjectRegistry::load()?;

    let view = if let Some(path) = add {
        let target = name.clone().expect("checked above: --add requires NAME");
        // Scratch clone: run the SAME `ProjectRegistry::add` the apply
        // path uses, so a preview and its `--confirm` always agree
        // (see the doc comment above) and the previewed path is
        // already absolutized.
        let mut scratch = registry.clone();
        scratch.add(&target, path)?;
        let entry = scratch
            .get(&target)
            .expect("add just inserted this name into the scratch clone")
            .clone();
        if dry_run {
            ProjectView {
                op: ProjectOp::Add,
                dry_run: true,
                name: Some(target),
                new_name: None,
                path: Some(entry.path.display().to_string()),
                entries: Vec::new(),
            }
        } else {
            registry = scratch;
            registry.save()?;
            ProjectView {
                op: ProjectOp::Add,
                dry_run: false,
                name: Some(target),
                new_name: None,
                path: Some(entry.path.display().to_string()),
                entries: Vec::new(),
            }
        }
    } else if remove {
        let target = name.clone().expect("checked above: --remove requires NAME");
        let mut scratch = registry.clone();
        let former_path = scratch.get(&target).map(|e| e.path.display().to_string());
        scratch.remove(&target)?;
        if dry_run {
            ProjectView {
                op: ProjectOp::Remove,
                dry_run: true,
                name: Some(target),
                new_name: None,
                path: former_path,
                entries: Vec::new(),
            }
        } else {
            registry = scratch;
            registry.save()?;
            ProjectView {
                op: ProjectOp::Remove,
                dry_run: false,
                name: Some(target),
                new_name: None,
                path: former_path,
                entries: Vec::new(),
            }
        }
    } else if let Some(new_name) = rename {
        let old = name.clone().expect("checked above: --rename requires NAME");
        let mut scratch = registry.clone();
        scratch.rename(&old, &new_name)?;
        if dry_run {
            ProjectView {
                op: ProjectOp::Rename,
                dry_run: true,
                name: Some(old),
                new_name: Some(new_name),
                path: None,
                entries: Vec::new(),
            }
        } else {
            registry = scratch;
            registry.save()?;
            ProjectView {
                op: ProjectOp::Rename,
                dry_run: false,
                name: Some(old),
                new_name: Some(new_name),
                path: None,
                entries: Vec::new(),
            }
        }
    } else if let Some(path) = reassign {
        let target = name.clone().expect("checked above: --reassign requires NAME");
        let mut scratch = registry.clone();
        scratch.reassign(&target, path)?;
        let entry = scratch
            .get(&target)
            .expect("reassign just updated this name in the scratch clone")
            .clone();
        if dry_run {
            ProjectView {
                op: ProjectOp::Reassign,
                dry_run: true,
                name: Some(target),
                new_name: None,
                path: Some(entry.path.display().to_string()),
                entries: Vec::new(),
            }
        } else {
            registry = scratch;
            registry.save()?;
            ProjectView {
                op: ProjectOp::Reassign,
                dry_run: false,
                name: Some(target),
                new_name: None,
                path: Some(entry.path.display().to_string()),
                entries: Vec::new(),
            }
        }
    } else if let Some(target) = name {
        // Show.
        let entries = match registry.get(&target) {
            Some(entry) => vec![entry_view(summarize_entry(&target, entry, SystemTime::now()))],
            None => {
                let known: Vec<String> = registry.list().map(|(n, _)| n.to_owned()).collect();
                return Err(UmbodError::NotFound(format!(
                    "no project named `{target}` (known projects: {known:?})"
                ))
                .into());
            }
        };
        ProjectView {
            op: ProjectOp::Show,
            dry_run: true,
            name: Some(target),
            new_name: None,
            path: None,
            entries,
        }
    } else {
        // List.
        let entries: Vec<ProjectEntryView> = summarize_registry(&registry, SystemTime::now())
            .into_iter()
            .map(entry_view)
            .collect();
        ProjectView {
            op: ProjectOp::List,
            dry_run: true,
            name: None,
            new_name: None,
            path: None,
            entries,
        }
    };

    emit_view(&view, || view.to_document(), mode, color, &mut std::io::stdout())
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::strip_sgr;
    use crate::ux::render::doc::RETIRED_GLYPHS;
    use crate::ux::render::human::HumanRenderer;
    use crate::ux::render::llm::LlmRenderer;

    fn entry(name: &str, path: &str) -> ProjectEntryView {
        ProjectEntryView {
            name: name.to_owned(),
            path: path.to_owned(),
            state: None,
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
            entries: {
                let mut active = entry("alpha", "/abs/alpha");
                active.state = Some(TopicState::Active);
                vec![active, entry("a-much-longer-project-name", "/abs/long")]
            },
        };
        let doc = view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        match &doc.blocks[1] {
            Block::Table { rows, .. } => assert_eq!(rows.len(), 2),
            other => panic!("expected Table block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);

        // G4 (project): colour forced ON. active is green (32); no state is
        // muted (2;90). Expected SGRs come from the locked colour spec.
        let on = ColorConfig::forced();
        let human = HumanRenderer::new(&on).render(&doc);
        assert!(human.contains("\x1b[32malpha\x1b[0m"), "stated name not green: {human:?}");
        assert!(
            human.contains("\x1b[2;90ma-much-longer-project-name\x1b[0m"),
            "stateless name not muted: {human:?}"
        );
        let offsets: Vec<usize> = strip_sgr(&human)
            .lines()
            .filter(|l| l.contains("/abs/"))
            .map(|l| l.find("/abs/").unwrap())
            .collect();
        assert_eq!(offsets.len(), 2, "both rows found: {human:?}");
        assert_eq!(offsets[0], offsets[1], "path column misaligned: {human:?}");

        // G5 (project): the LLM face states each row's state as a word.
        let llm = LlmRenderer::new().render(&doc);
        let line_of = |name: &str| {
            llm.lines()
                .find(|l| l.contains(&format!("name={name};")))
                .unwrap_or_else(|| panic!("no row for {name}: {llm}"))
                .to_owned()
        };
        assert!(line_of("alpha").contains("state=active"), "{llm}");
        assert!(line_of("a-much-longer-project-name").contains("state=none"), "{llm}");
    }

    #[test]
    fn show_view_produces_callout_and_key_values() {
        let view = ProjectView {
            op: ProjectOp::Show,
            dry_run: true,
            name: Some("alpha".to_owned()),
            new_name: None,
            path: None,
            entries: {
                let mut e = entry("alpha", "/abs/alpha");
                e.state = Some(TopicState::NeedsPiReview);
                vec![e]
            },
        };
        let doc = view.to_document();
        assert!(matches!(doc.blocks[0], Block::Callout { .. }));
        match &doc.blocks[1] {
            Block::KeyValues(kvs) => {
                let state = kvs.iter().find(|(k, _)| k == "state").expect("a `state` row");
                assert_eq!(state.1, Field::State(TopicState::NeedsPiReview));
                // The name is painted by the same state as in list mode.
                let name = kvs.iter().find(|(k, _)| k == "name").expect("a `name` row");
                assert_eq!(
                    name.1,
                    Field::StatedId {
                        text: "alpha".to_owned(),
                        state: Some(TopicState::NeedsPiReview),
                    }
                );
            }
            other => panic!("expected KeyValues block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);

        // No state: a plain `-` row, never a missing row.
        let stateless = ProjectView {
            entries: vec![entry("alpha", "/abs/alpha")],
            ..view
        };
        match &stateless.to_document().blocks[1] {
            Block::KeyValues(kvs) => {
                let state = kvs.iter().find(|(k, _)| k == "state").expect("a `state` row");
                assert_eq!(state.1, Field::Plain("-".to_owned()));
            }
            other => panic!("expected KeyValues block, got {other:?}"),
        }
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
