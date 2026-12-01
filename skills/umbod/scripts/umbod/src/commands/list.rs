//! `umbod list` — the top rung of the `list` → `status` → `show` zoom
//! ladder: every registered project's health and how many of its
//! topics need the PI, at a glance.
//!
//! Peer of [`crate::commands::project`] (view struct + `to_document` +
//! `emit_view`), but reads the cross-project registry AND, for every
//! healthy entry, that project's own `__threads__/` — never a git
//! repository (filesystem only; orphan-cycle advisories stay in
//! `status`/`show`).
//!
//!
//! The registry walk, health taxonomy and per-project aggregates live in
//! [`crate::commands::shared::project_summary`] (see its docs for why
//! `status::build_row_view` is not reused); this module only turns each
//! [`RegisteredSummary`] into a row and renders it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::shared::project_summary::{
    health_label, summarize_registry, ProjectHealth, RegisteredSummary,
};
use crate::config::ProjectRegistry;
use crate::state::TopicState;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::emit_view;

// ---------------------------------------------------------------------------
// Typed view — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// The remedy line named in this row's `warn:` callout when
/// `health != Ok`. `None` for a healthy row (never rendered).
fn remedy_for(name: &str, health: ProjectHealth) -> Option<String> {
    match health {
        ProjectHealth::Ok => None,
        ProjectHealth::Missing | ProjectHealth::NotAProject => Some(format!(
            "umbod project {name} --reassign <path>` (or `umbod project {name} --remove`)"
        )),
        ProjectHealth::Unreadable => Some(format!("umbod --project {name} validate")),
    }
}

/// One registered project's row, as surfaced to the renderer / JSON
/// output.
///
/// The numeric/`by_state` fields are `Option` so an unhealthy row
/// serialises them as JSON `null` — present, never absent, so a script
/// consuming `--json` can rely on the key existing regardless of
/// `health`.
#[derive(Debug, Clone, Serialize)]
pub struct ListRowView {
    /// Registered project name.
    pub name: String,
    /// Registered (resolved, absolutized) filesystem path.
    pub path: String,
    /// `true` iff the global `--project`/`--directory`/cwd resolution
    /// for THIS invocation resolves to this row's project.
    pub current: bool,
    /// This project's observed health.
    pub health: ProjectHealth,
    /// Most urgent effective topic state of this project (kebab-case in
    /// JSON). `None` (JSON `null`, key always present) when `health` is
    /// not `Ok` or the project has no topics.
    pub state: Option<TopicState>,
    /// Count of non-closed topics. `None` (JSON `null`) unless `health`
    /// is `Ok`.
    pub open: Option<u64>,
    /// Count of topics that need the PI (see the summary module's
    /// `needs_you` predicate). `None` (JSON `null`) unless `health` is
    /// `Ok`.
    pub needs_you: Option<u64>,
    /// Total open-question count across this project's topics. `None`
    /// (JSON `null`) unless `health` is `Ok`.
    pub open_questions: Option<u64>,
    /// Minimum `compute_age_days` over this project's non-closed
    /// topics. `None` (JSON `null`) when `health` is not `Ok`, OR when
    /// `health` is `Ok` but no topic yields an age.
    pub idle_days: Option<u64>,
    /// Count of topics per stored state (including `closed`). `None`
    /// (JSON `null`) unless `health` is `Ok`.
    pub by_state: Option<BTreeMap<String, u64>>,
    /// Human-readable detail for an `Unreadable` row's `warn:` callout
    /// (the underlying parse error). Never serialised — internal to
    /// `to_document` only.
    #[serde(skip)]
    pub detail: Option<String>,
}

impl ListRowView {
    /// Build a row from one registry walk result. `current` starts
    /// `false`; [`run`] marks the `(here)` row afterwards.
    fn from_summary(reg: RegisteredSummary) -> Self {
        let RegisteredSummary { name, registered_path, resolved, summary } = reg;
        // The row's `path` is the resolved path (the registered one when
        // resolution failed).
        let path = resolved.unwrap_or(registered_path).display().to_string();
        Self {
            name,
            path,
            current: false,
            health: summary.health,
            state: summary.state,
            open: summary.open,
            needs_you: summary.needs_you,
            open_questions: summary.open_questions,
            idle_days: summary.idle_days,
            by_state: summary.by_state,
            detail: summary.detail,
        }
    }
}

/// Complete typed view of `umbod list`.
///
/// `#[serde(transparent)]` so the JSON output is the bare rows array
/// (`[{...}, ...]`), matching the array-not-wrapper convention
/// `umbod status` uses — never a `{"rows": [...]}` envelope.
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct ListView {
    rows: Vec<ListRowView>,
}

impl ListView {
    /// Derive the presentation [`Document`] for human/LLM rendering.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(Some("umbod list".to_owned()));

        if self.rows.is_empty() {
            doc.push(Block::Empty(
                "no registered projects; run `umbod discover <path> --recursive` to find some"
                    .to_owned(),
            ));
            return doc;
        }

        let headers = vec![
            "project".to_owned(),
            "health".to_owned(),
            "open".to_owned(),
            "needs-you".to_owned(),
            "idle(days)".to_owned(),
            "path".to_owned(),
        ];

        let rows: Vec<Vec<Field>> = self
            .rows
            .iter()
            .map(|row| {
                let text = if row.current {
                    format!("{} (here)", row.name)
                } else {
                    row.name.clone()
                };
                let name_field = Field::StatedId { text, state: row.state };
                let health_field = Field::Severity {
                    text: health_label(row.health).to_owned(),
                    severity: if row.health == ProjectHealth::Ok {
                        Severity::Ok
                    } else {
                        Severity::Bad
                    },
                };
                let open_field = row.open.map_or_else(|| Field::Plain("-".to_owned()), Field::Count);
                let needs_you_field =
                    row.needs_you.map_or_else(|| Field::Plain("-".to_owned()), Field::Count);
                let idle_field = Field::Plain(row.idle_days.map_or_else(|| "-".to_owned(), |d| d.to_string()));
                vec![
                    name_field,
                    health_field,
                    open_field,
                    needs_you_field,
                    idle_field,
                    Field::Path(PathBuf::from(&row.path)),
                ]
            })
            .collect();

        doc.push(Block::Table {
            headers,
            rows,
            max_col_width: None,
        });

        let needs_you_total: u64 = self.rows.iter().filter_map(|r| r.needs_you).sum();
        doc.push(Block::Callout {
            severity: Severity::Info,
            text: format!(
                "{} registered project(s); {} need you",
                self.rows.len(),
                needs_you_total
            ),
        });

        for row in &self.rows {
            if let Some(remedy) = remedy_for(&row.name, row.health) {
                let mut text = format!(
                    "`{}` is {}; remedy: `{remedy}`",
                    row.name,
                    health_label(row.health),
                );
                if let Some(detail) = &row.detail {
                    text.push_str(&format!(" ({detail})"));
                }
                doc.push(Block::Callout {
                    severity: Severity::Warn,
                    text,
                });
            }
        }

        doc.push(Block::Paragraph("Zoom in: umbod --project <name> status".to_owned()));

        doc
    }
}

// ---------------------------------------------------------------------------
// Run entry point
// ---------------------------------------------------------------------------

/// Handle `umbod list`.
///
/// `here` is the already-resolved project root for THIS invocation, if
/// any (`main::dispatch` passes `main::resolve_project_root(&args).ok()`
/// — a resolution failure just means no row gets the `(here)` marker,
/// never a hard error for `list` itself). A row is marked `current`
/// when `here`'s canonicalized path equals that row's registered path,
/// also canonicalized, so a registered path reached through a symlink
/// still matches.
///
/// # Errors
///
/// Returns an error only if the registry file itself fails to load, or
/// if rendering fails. A single unhealthy registered project never
/// aborts the call — see [`ProjectHealth`].
pub fn run(here: Option<&Path>, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let registry = ProjectRegistry::load()?;
    let now = SystemTime::now();
    let here_canon: Option<PathBuf> = here.and_then(|p| std::fs::canonicalize(p).ok());

    let mut rows: Vec<ListRowView> = Vec::new();
    let mut roots: Vec<Option<PathBuf>> = Vec::new();
    for reg in summarize_registry(&registry, now) {
        roots.push(reg.resolved.as_deref().and_then(|p| std::fs::canonicalize(p).ok()));
        rows.push(ListRowView::from_summary(reg));
    }

    // `(here)` marks the registered project whose root is the DEEPEST
    // ancestor-or-self of the resolved cwd, so running from inside a
    // project (e.g. `__threads__/<topic>/`) still marks it, and a project
    // nested inside another wins over its parent. `Path::starts_with`
    // compares whole components, so `/a/proj` never matches `/a/proj-2`.
    if let Some(h) = here_canon.as_deref() {
        let deepest = roots
            .iter()
            .enumerate()
            .filter_map(|(i, root)| root.as_deref().filter(|r| h.starts_with(r)).map(|r| (i, r)))
            .max_by_key(|(_, r)| r.components().count())
            .map(|(i, _)| i);
        if let Some(i) = deepest {
            // INDEX: `i` comes from enumerating `roots`, which has exactly
            // one entry per `rows` entry (both pushed in the loop above).
            rows[i].current = true;
        }
    }

    let view = ListView { rows };
    emit_view(&view, || view.to_document(), mode, color, &mut std::io::stdout())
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

    fn healthy_row(name: &str, needs_you: u64) -> ListRowView {
        ListRowView {
            name: name.to_owned(),
            path: format!("/abs/{name}"),
            current: false,
            health: ProjectHealth::Ok,
            state: None,
            open: Some(3),
            needs_you: Some(needs_you),
            open_questions: Some(1),
            idle_days: Some(2),
            by_state: Some(BTreeMap::new()),
            detail: None,
        }
    }

    fn unhealthy_row(name: &str, health: ProjectHealth, detail: Option<&str>) -> ListRowView {
        ListRowView {
            name: name.to_owned(),
            path: format!("/abs/{name}"),
            current: false,
            health,
            state: None,
            open: None,
            needs_you: None,
            open_questions: None,
            idle_days: None,
            by_state: None,
            detail: detail.map(str::to_owned),
        }
    }

    fn assert_no_retired_glyphs(doc: &Document) {
        let color = ColorConfig::disabled();
        let human = HumanRenderer::new(&color).render(doc);
        let llm = LlmRenderer::new().render(doc);
        for &glyph in RETIRED_GLYPHS {
            assert!(!human.contains(glyph), "retired glyph `{glyph}` in human output: {human}");
            assert!(!llm.contains(glyph), "retired glyph `{glyph}` in llm output: {llm}");
        }
    }

    // --- to_document ------------------------------------------------------

    #[test]
    fn empty_view_produces_empty_block_naming_discover() {
        let view = ListView { rows: vec![] };
        let doc = view.to_document();
        assert_eq!(doc.blocks.len(), 1);
        match &doc.blocks[0] {
            Block::Empty(text) => assert!(text.contains("umbod discover") && text.contains("--recursive")),
            other => panic!("expected Empty block, got {other:?}"),
        }
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn nonempty_view_produces_table_then_info_callout() {
        let mut stated = healthy_row("alpha", 1);
        stated.state = Some(TopicState::NeedsPiReview);
        let unstated = healthy_row("a-much-longer-project-name", 0); // state None
        let view = ListView {
            rows: vec![stated, unstated],
        };
        let doc = view.to_document();
        match &doc.blocks[0] {
            Block::Table { headers, rows, .. } => {
                assert_eq!(
                    headers,
                    &vec![
                        "project".to_owned(),
                        "health".to_owned(),
                        "open".to_owned(),
                        "needs-you".to_owned(),
                        "idle(days)".to_owned(),
                        "path".to_owned(),
                    ]
                );
                assert_eq!(rows.len(), 2);
            }
            other => panic!("expected Table block, got {other:?}"),
        }
        match &doc.blocks[1] {
            Block::Callout { severity, text } => {
                assert_eq!(*severity, Severity::Info);
                assert!(text.contains("2 registered project(s)"));
                assert!(text.contains("1 need you"));
            }
            other => panic!("expected Callout block, got {other:?}"),
        }

        // G4: colour forced ON. needs-pi-review is yellow (33); no state is
        // muted (2;90). Expected SGRs come from the locked colour spec.
        let on = ColorConfig::forced();
        let human = HumanRenderer::new(&on).render(&doc);
        assert!(human.contains("\x1b[33malpha\x1b[0m"), "stated name not yellow: {human:?}");
        assert!(
            human.contains("\x1b[2;90ma-much-longer-project-name\x1b[0m"),
            "stateless name not muted: {human:?}"
        );
        let offsets: Vec<usize> = strip_sgr(&human)
            .lines()
            .filter(|l| l.contains("alpha") || l.contains("a-much-longer"))
            .map(|l| l.find("ok").expect("health word on the row"))
            .collect();
        assert_eq!(offsets.len(), 2, "both rows found: {human:?}");
        assert_eq!(offsets[0], offsets[1], "health column misaligned: {human:?}");

        // G5: the LLM face states each row's state as a word.
        let llm = LlmRenderer::new().render(&doc);
        let line_of = |name: &str| {
            llm.lines()
                .find(|l| l.contains(&format!("project={name}")))
                .unwrap_or_else(|| panic!("no row for {name}: {llm}"))
                .to_owned()
        };
        assert!(line_of("alpha").contains("state=needs-pi-review"), "{llm}");
        assert!(line_of("a-much-longer-project-name").contains("state=none"), "{llm}");
        assert_no_retired_glyphs(&doc);
    }

    /// Strip SGR sequences (`ESC [ ... m`) so offsets can be compared on
    /// the visible text.
    fn strip_sgr(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' {
                for t in chars.by_ref() {
                    if t == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn unhealthy_row_gets_a_warn_callout_naming_its_remedy() {
        let view = ListView {
            rows: vec![unhealthy_row("ghost", ProjectHealth::Missing, None)],
        };
        let doc = view.to_document();
        let warn = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Callout { severity: Severity::Warn, text } => Some(text.clone()),
                _ => None,
            })
            .expect("expected a Warn callout for the unhealthy row");
        assert!(warn.contains("ghost"));
        assert!(warn.contains("--reassign") || warn.contains("--remove"));
        assert_no_retired_glyphs(&doc);
    }

    #[test]
    fn unreadable_row_remedy_names_validate_and_includes_detail() {
        let view = ListView {
            rows: vec![unhealthy_row(
                "broken",
                ProjectHealth::Unreadable,
                Some("STATUS.md: missing `state` field"),
            )],
        };
        let doc = view.to_document();
        let warn = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Callout { severity: Severity::Warn, text } => Some(text.clone()),
                _ => None,
            })
            .expect("expected a Warn callout");
        assert!(warn.contains("validate"));
        assert!(warn.contains("missing `state` field"));
    }

    #[test]
    fn current_row_gets_here_suffix_in_the_id_column() {
        let mut row = healthy_row("alpha", 0);
        row.current = true;
        let view = ListView { rows: vec![row] };
        let doc = view.to_document();
        match &doc.blocks[0] {
            Block::Table { rows, .. } => match &rows[0][0] {
                Field::StatedId { text, .. } => {
                    assert!(text.contains("(here)"), "unexpected id text: {text}");
                }
                other => panic!("expected Field::StatedId, got {other:?}"),
            },
            other => panic!("expected Table block, got {other:?}"),
        }
    }

    #[test]
    fn zoom_in_line_appears_after_every_row_is_rendered() {
        let view = ListView {
            rows: vec![healthy_row("alpha", 0)],
        };
        let doc = view.to_document();
        let has_zoom_line = doc.blocks.iter().any(|b| match b {
            Block::Paragraph(text) => text.contains("Zoom in") && text.contains("status"),
            _ => false,
        });
        assert!(has_zoom_line, "expected a Zoom-in hint paragraph: {doc:?}");
    }

    #[test]
    fn table_never_carries_an_open_qs_column() {
        let view = ListView {
            rows: vec![healthy_row("alpha", 0)],
        };
        let doc = view.to_document();
        match &doc.blocks[0] {
            Block::Table { headers, .. } => {
                assert!(!headers.iter().any(|h| h == "open-Qs"));
            }
            other => panic!("expected Table block, got {other:?}"),
        }
    }
}
