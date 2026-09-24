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
//! ## Why this does not reuse `status::build_row_view`
//!
//! `build_row_view` (`crate::commands::pi::status`) does
//! `count_open(topic).unwrap_or(0)`, silently turning a malformed
//! `QUESTIONS.md` into zero questions. That is acceptable for `status`
//! (existing, locked behaviour), but `list` exists specifically to
//! surface attention across projects — swallowing a parse error into a
//! silent zero would hide exactly the thing a PI is scanning for. So
//! `list` calls [`crate::questions::count_open`] itself and maps any
//! error to [`ProjectHealth::Unreadable`]. `build_row_view` also
//! validates HANDOFF and reads stall counters — wasted work across
//! every registered project — so the only piece reused from `status`
//! is [`crate::commands::pi::status::compute_age_days`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::pi::status::compute_age_days;
use crate::config::ProjectRegistry;
use crate::questions::count_open;
use crate::state::TopicState;
use crate::topics::{enumerate_topics, is_umbod_project};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::emit_view;

// ---------------------------------------------------------------------------
// Typed view — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// Health of one registered project, as observed at `list` time.
///
/// One bad project never aborts the whole list: a non-`Ok` row still
/// gets a row (with `-`-shaped numeric fields — `null` in JSON) plus a
/// `warn:` callout naming its remedy. Exit stays 0 unless the registry
/// file itself fails to load.
// EXHAUSTIVE: the health taxonomy is a locked design decision (campaign
// Gotchas); a fifth value is a deliberate UX change, not a forward-compat
// extension point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectHealth {
    /// The registry's path resolves, exists, is a genuine umbod
    /// project, and every topic under it parsed cleanly.
    Ok,
    /// The resolved registry path does not exist.
    Missing,
    /// The resolved path exists but has no `__threads__/` (not, or no
    /// longer, an umbod project).
    NotAProject,
    /// `__threads__/` exists but [`enumerate_topics`] or a per-topic
    /// [`count_open`] returned an error.
    Unreadable,
}

/// String label for a [`ProjectHealth`] value (kebab-case, mirrors the
/// `Serialize` output — used by [`ListView::to_document`] so the human
/// and LLM renderers never hand-roll a second copy of this mapping).
// EXHAUSTIVE: mirrors `ProjectHealth`'s own closed variant set.
fn health_label(h: ProjectHealth) -> &'static str {
    match h {
        ProjectHealth::Ok => "ok",
        ProjectHealth::Missing => "missing",
        ProjectHealth::NotAProject => "not-a-project",
        ProjectHealth::Unreadable => "unreadable",
    }
}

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
    /// Count of non-closed topics. `None` (JSON `null`) unless `health`
    /// is `Ok`.
    pub open: Option<u64>,
    /// Count of topics that need the PI (see the module-level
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
                let name_field = if row.current {
                    Field::Id(format!("{} (here)", row.name))
                } else {
                    Field::Id(row.name.clone())
                };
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
// `needs-you` predicate
// ---------------------------------------------------------------------------

/// Does a topic in `state` (with `open_questions` open questions, hard
/// or soft) need the PI?
///
/// Locked definition (campaign Gotchas): a topic counts once iff its
/// stored state is `needs-pi-review`, `stalled`, or legacy `blocked`,
/// OR it has at least one open question. `paused` and `closed` never
/// count. `closed` topics are filtered out by the caller before this is
/// ever consulted (see [`summarize_project`]), so there is no `Closed`
/// arm here beyond the exhaustive match requiring one.
// EXHAUSTIVE: the FSM's seven states are a closed set (see
// `crate::state::TopicState`); a new state must deliberately update
// this predicate too.
fn needs_you(state: TopicState, open_questions: usize) -> bool {
    match state {
        TopicState::NeedsPiReview | TopicState::Stalled | TopicState::Blocked => true,
        TopicState::Paused | TopicState::Closed => false,
        TopicState::Active | TopicState::PiReviewed => open_questions > 0,
    }
}

// ---------------------------------------------------------------------------
// Per-project summary
// ---------------------------------------------------------------------------

/// Summarize one registered project's health and topic aggregates.
///
/// `name`/`current` are left at their defaults (`String::new()` /
/// `false`) — the caller ([`run`]) fills them in, since this function
/// only ever sees the resolved filesystem `path`.
fn summarize_project(path: &Path, now: SystemTime) -> ListRowView {
    let path_str = path.display().to_string();
    let unhealthy = |health: ProjectHealth, detail: Option<String>| ListRowView {
        name: String::new(),
        path: path_str.clone(),
        current: false,
        health,
        open: None,
        needs_you: None,
        open_questions: None,
        idle_days: None,
        by_state: None,
        detail,
    };

    if !path.exists() {
        return unhealthy(ProjectHealth::Missing, None);
    }
    if !is_umbod_project(path) {
        return unhealthy(ProjectHealth::NotAProject, None);
    }
    let topics = match enumerate_topics(path) {
        Ok(t) => t,
        Err(e) => return unhealthy(ProjectHealth::Unreadable, Some(e.to_string())),
    };

    let mut open: u64 = 0;
    let mut needs_you_count: u64 = 0;
    let mut open_questions: u64 = 0;
    let mut idle_days: Option<u64> = None;
    let mut by_state: BTreeMap<String, u64> = BTreeMap::new();

    for topic in &topics {
        let state = topic.status.state;
        *by_state.entry(state.to_string()).or_insert(0) += 1;

        let oq = match count_open(topic) {
            Ok(n) => n,
            Err(e) => return unhealthy(ProjectHealth::Unreadable, Some(e.to_string())),
        };

        if state == TopicState::Closed {
            // Closed topics are excluded from `open`/`needs_you`/
            // `open_questions`/`idle_days` — only `by_state` (above)
            // still counts them.
            continue;
        }

        open += 1;
        // CAST: `oq` is `usize`; widening to `u64` is safe — question
        // counts are small non-negative integers (mirrors
        // `crate::commands::pi::status`'s identical cast).
        open_questions += oq as u64;
        if needs_you(state, oq) {
            needs_you_count += 1;
        }
        if let Some(age) = compute_age_days(topic, now) {
            idle_days = Some(idle_days.map_or(age, |min| min.min(age)));
        }
    }

    ListRowView {
        name: String::new(),
        path: path_str,
        current: false,
        health: ProjectHealth::Ok,
        open: Some(open),
        needs_you: Some(needs_you_count),
        open_questions: Some(open_questions),
        idle_days,
        by_state: Some(by_state),
        detail: None,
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
    for (name, entry) in registry.list() {
        let resolved = entry.resolved_path()?;
        let mut row = summarize_project(&resolved, now);
        row.name = name.to_owned();
        roots.push(std::fs::canonicalize(&resolved).ok());
        rows.push(row);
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

    // --- needs_you predicate --------------------------------------------

    #[test]
    fn needs_you_true_for_needs_pi_review_stalled_and_legacy_blocked() {
        assert!(needs_you(TopicState::NeedsPiReview, 0));
        assert!(needs_you(TopicState::Stalled, 0));
        assert!(needs_you(TopicState::Blocked, 0));
    }

    #[test]
    fn needs_you_false_for_paused_and_closed_regardless_of_open_questions() {
        assert!(!needs_you(TopicState::Paused, 5));
        assert!(!needs_you(TopicState::Closed, 5));
    }

    #[test]
    fn needs_you_active_and_pi_reviewed_depend_on_open_questions() {
        assert!(!needs_you(TopicState::Active, 0));
        assert!(needs_you(TopicState::Active, 1));
        assert!(!needs_you(TopicState::PiReviewed, 0));
        assert!(needs_you(TopicState::PiReviewed, 1));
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
        let view = ListView {
            rows: vec![healthy_row("alpha", 0), healthy_row("beta", 1)],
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
        assert_no_retired_glyphs(&doc);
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
                Field::Id(text) => assert!(text.contains("(here)"), "unexpected id text: {text}"),
                other => panic!("expected Field::Id, got {other:?}"),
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
