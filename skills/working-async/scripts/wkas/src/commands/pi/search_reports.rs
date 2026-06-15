//! `wkas search-reports <query> [--topic X] [--type Y]` — grep
//! `__reports__/` and surface filename + matching lines.
//!
//! Filename convention (per the writing-reports skill referenced by
//! the design plan): `<round>-<name>_v<version>.md` under
//! `__reports__/<topic>/`. The `--type` filter does **prefix match**
//! on the `<name>` segment (i.e. ignoring the `<round>-` prefix and
//! the `_v<version>.md` suffix).
//!
//! ## Architecture
//!
//! One [`SearchReportsView`] is the single data source for all three
//! output modes: JSON serialises it directly via `serde`, human and LLM
//! faces are derived from [`SearchReportsView::to_document`] and passed
//! to [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Serialize;
use walkdir::WalkDir;

use crate::cli::{OutputMode, ReportType};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// SearchReportsView — the single source of truth
// ---------------------------------------------------------------------------

/// One matched line inside a file hit.
///
/// Field names match the previous `json!` payload so the JSON schema
/// is byte-stable for any existing consumer.
#[derive(Debug, Clone, Serialize)]
pub struct MatchLineView {
    /// 1-based line number.
    pub line: u32,
    /// Verbatim line text (trim_end).
    pub text: String,
}

/// One file's search results.
///
/// Field names and ordering match the previous inline `json!` output
/// (`path`, `topic`, `name_segment`, `matches`) so no JSON consumer
/// is broken.
#[derive(Debug, Clone, Serialize)]
pub struct FileHitView {
    /// Absolute path to the report file.
    pub path: String,
    /// Topic directory name (the component just below `__reports__/`).
    pub topic: String,
    /// Name segment extracted from `<round>-<name>_v<version>.md`.
    pub name_segment: String,
    /// Matched lines within the file.
    pub matches: Vec<MatchLineView>,
}

/// Complete, typed view of a `wkas search-reports` result.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view.hits)` — schema
///   unchanged (array of `{path, topic, name_segment, matches[{line,text}]}`).
/// - `--format human`: [`SearchReportsView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`SearchReportsView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
pub struct SearchReportsView {
    /// Per-file hits; serialised directly as a JSON array.
    pub hits: Vec<FileHitView>,
    /// The query string (kept for the empty-result message).
    #[serde(skip)]
    pub query: String,
}

impl SearchReportsView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(None);

        if self.hits.is_empty() {
            doc.push(Block::Empty(format!(
                "no matches for `{}`",
                self.query
            )));
            return doc;
        }

        for hit in &self.hits {
            let path = PathBuf::from(&hit.path);
            // Path rendered via Field::Path so HumanRenderer calls
            // paint_path on it (canonical cyan / LS_COLORS colour).
            let meta_label = format!("topic={}  name={}", hit.topic, hit.name_segment);
            let match_items: Vec<String> = hit
                .matches
                .iter()
                .map(|m| format!("{}: {}", m.line, m.text))
                .collect();

            doc.push(Block::Section {
                // Section title carries the file path as a plain string for
                // the heading; the Field::Path entry below drives paint_path.
                title: path.display().to_string(),
                blocks: vec![
                    // Path as Field::Path → paint_path (coloured paths).
                    // Dim meta below it: topic= name= as plain label.
                    Block::KeyValues(vec![
                        (
                            "path".to_owned(),
                            Field::Path(path.clone()),
                        ),
                        (
                            "meta".to_owned(),
                            Field::Plain(meta_label),
                        ),
                    ]),
                    // Matched lines as a list: `N: text`
                    Block::List {
                        ordered: false,
                        items: match_items,
                    },
                ],
                accent: None,
            });
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run `wkas search-reports`, writing to stdout.
///
/// `topic_filter` restricts the walk to one topic subdir under
/// `__reports__/`. `type_filter` does prefix-match on the `<name>`
/// segment of `<round>-<name>_v<version>.md`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any filesystem walk failure that
/// is not "directory missing" (an absent `__reports__/` returns the
/// empty result without erroring).
pub fn run_search_reports(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_search_reports_to_writer(
        project_root,
        query,
        topic_filter,
        type_filter,
        mode,
        color,
        &mut stdout,
    )
}

/// Same as [`run_search_reports`] but accepts `json_mode: bool` for
/// backward compatibility with existing integration tests.
///
/// `true` → [`OutputMode::Json`]; `false` → [`OutputMode::Human`]
/// with colour disabled (no TTY context is available here).
/// Tests that need LLM mode or a live [`ColorConfig`] should use
/// [`run_search_reports_with_mode`] directly.
///
/// # Errors
///
/// See [`run_search_reports`]. Additionally returns I/O errors from `out`.
// Exposed as `pub` for integration tests that import it from the lib;
// the binary shim calls `run_search_reports` instead, so the binary sees
// this as dead code even though integration tests consume it via the lib.
#[allow(dead_code)]
pub fn run_search_reports_to<W: std::io::Write>(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    let mode = if json_mode {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let color = ColorConfig::disabled();
    run_search_reports_to_writer(
        project_root,
        query,
        topic_filter,
        type_filter,
        mode,
        &color,
        out,
    )
}

/// Same as [`run_search_reports`] but writes into the supplied writer
/// and accepts an explicit [`OutputMode`] and [`ColorConfig`].
///
/// This is the primary entry point for tests that need to control the
/// output mode (e.g. LLM mode tests).
///
/// # Errors
///
/// See [`run_search_reports`]. Additionally returns I/O errors from `out`.
// Exposed as `pub` for integration tests that need all three modes;
// the binary shim uses `run_search_reports` (stdout path) directly.
#[allow(dead_code)]
pub fn run_search_reports_with_mode<W: std::io::Write>(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    run_search_reports_to_writer(
        project_root,
        query,
        topic_filter,
        type_filter,
        mode,
        color,
        out,
    )
}

/// Internal implementation shared by all public entry points.
fn run_search_reports_to_writer<W: std::io::Write>(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let view = build_search_reports_view(project_root, query, topic_filter, type_filter)?;

    match mode {
        OutputMode::Json => {
            // Serialise only the hits array — the JSON schema is the array,
            // not the wrapper struct, so consumers see an unchanged contract.
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view.hits)
                    .unwrap_or_else(|_| "[]".to_owned()),
            )?;
        }
        OutputMode::Human => {
            let doc = view.to_document();
            let rendered = HumanRenderer::new(color).render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            let doc = view.to_document();
            let rendered = LlmRenderer::new().render(&doc);
            write!(out, "{rendered}")?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Data gathering
// ---------------------------------------------------------------------------

/// Gather all per-file hits into a [`SearchReportsView`].
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any filesystem walk failure that
/// is not "directory missing".
fn build_search_reports_view(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
) -> Result<SearchReportsView> {
    let reports_root = project_root.join("__reports__");
    let raw_hits = if reports_root.is_dir() {
        walk_reports(&reports_root, query, topic_filter, type_filter)?
    } else {
        Vec::new()
    };

    let hits: Vec<FileHitView> = raw_hits
        .into_iter()
        .map(|h| FileHitView {
            path: h.path.display().to_string(),
            topic: h.topic,
            name_segment: h.name_segment,
            matches: h
                .matches
                .into_iter()
                .map(|m| MatchLineView {
                    line: m.line,
                    text: m.text,
                })
                .collect(),
        })
        .collect();

    Ok(SearchReportsView {
        hits,
        query: query.to_owned(),
    })
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// One file's matches (internal, pre-view representation).
struct FileHit {
    path: PathBuf,
    topic: String,
    name_segment: String,
    matches: Vec<MatchLine>,
}

/// One line that matched the query (internal).
struct MatchLine {
    /// 1-based line number.
    line: u32,
    /// Verbatim line text (trim_end).
    text: String,
}

/// Walk `<reports_root>/<topic>/<round>-<name>_v<version>.md` and
/// collect [`FileHit`] entries that match `query`.
fn walk_reports(
    reports_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
) -> Result<Vec<FileHit>> {
    let mut hits: Vec<FileHit> = Vec::new();
    let type_prefix = type_filter.map(report_type_prefix);

    for entry in WalkDir::new(reports_root).follow_links(false).into_iter() {
        let entry = entry.with_context(|| format!("walking `{}`", reports_root.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        // BORROW: file_name returns Option<&OsStr>; only used for the
        // prefix tests against the report-filename grammar.
        let Some(file_name) = path.file_name().and_then(|os| os.to_str()) else {
            continue;
        };
        if !file_name.ends_with(".md") {
            continue;
        }
        // Determine the topic dir name (the path component just below
        // reports_root). Skip files that aren't exactly two levels deep.
        let rel = match path.strip_prefix(reports_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let comps: Vec<_> = rel.components().collect();
        if comps.len() != 2 {
            continue;
        }
        // INDEX: `comps` was just bounds-checked to have exactly 2
        // elements via the equality test above.
        let topic = comps[0].as_os_str().to_string_lossy().into_owned();
        if let Some(tf) = topic_filter {
            if topic != tf {
                continue;
            }
        }

        let Some((_round, rest)) = file_name.split_once('-') else {
            continue;
        };
        // Strip the `_v<digits>.md` suffix. Look for the *last* `_v`
        // followed by digits and `.md`.
        let name_segment = strip_version_suffix(rest).unwrap_or_else(|| rest.to_owned());
        if let Some(prefix) = type_prefix {
            if !name_segment.starts_with(prefix) {
                continue;
            }
        }

        // Read and grep the file.
        let body = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let mut matches: Vec<MatchLine> = Vec::new();
        for (idx, line) in body.lines().enumerate() {
            if line.contains(query) {
                // CAST: line numbers are 1-based and bounded by the
                // file's line count, which is well within u32 for any
                // editor-friendly file.
                #[allow(clippy::cast_possible_truncation)]
                let line_no = (idx + 1) as u32;
                matches.push(MatchLine {
                    line: line_no,
                    text: line.trim_end().to_owned(),
                });
            }
        }
        if matches.is_empty() {
            continue;
        }
        hits.push(FileHit {
            path: path.to_path_buf(),
            topic,
            name_segment,
            matches,
        });
    }
    Ok(hits)
}

/// Map a [`ReportType`] enum into the canonical `<name>` prefix used
/// in `__reports__/<topic>/<round>-<name>_v<version>.md`.
fn report_type_prefix(t: ReportType) -> &'static str {
    match t {
        ReportType::Analysis => "analysis",
        ReportType::Issue => "issue",
        ReportType::Test => "test",
        ReportType::Knowledge => "knowledge",
    }
}

/// Strip the `_v<digits>.md` suffix from a filename remainder.
///
/// Returns the leading `<name>` slice (or `None` when the suffix shape
/// did not match — caller falls back to the unstripped form so we
/// never silently swallow non-conforming files).
fn strip_version_suffix(rest: &str) -> Option<String> {
    let stripped = rest.strip_suffix(".md")?;
    let v_idx = stripped.rfind("_v")?;
    // INDEX: `v_idx` is an index into `stripped` produced by `rfind`;
    // splitting at v_idx is bounds-safe and on a UTF-8 boundary
    // because `_v` is pure ASCII.
    let (name, version) = stripped.split_at(v_idx);
    let after_v = version.strip_prefix("_v")?;
    if after_v.chars().all(|c| c.is_ascii_digit()) && !after_v.is_empty() {
        Some(name.to_owned())
    } else {
        None
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::{detect_for_writer, ColorConfig};

    fn color_on() -> ColorConfig {
        detect_for_writer(false, true)
    }

    /// Build a minimal [`SearchReportsView`] with one hit for unit tests.
    fn one_hit_view() -> SearchReportsView {
        SearchReportsView {
            hits: vec![FileHitView {
                path: "/tmp/__reports__/alpha/01-analysis-baseline_v1.md".to_owned(),
                topic: "alpha".to_owned(),
                name_segment: "analysis-baseline".to_owned(),
                matches: vec![
                    MatchLineView {
                        line: 3,
                        text: "Disulfide bond pattern looks canonical.".to_owned(),
                    },
                ],
            }],
            query: "Disulfide".to_owned(),
        }
    }

    // -----------------------------------------------------------------------
    // to_document: structural shape
    // -----------------------------------------------------------------------

    #[test]
    fn to_document_one_hit_produces_one_section() {
        let view = one_hit_view();
        let doc = view.to_document();
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert_eq!(section_count, 1, "one hit must produce exactly one section");
    }

    #[test]
    fn to_document_empty_produces_empty_block() {
        let view = SearchReportsView {
            hits: Vec::new(),
            query: "needle".to_owned(),
        };
        let doc = view.to_document();
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "zero hits must produce an Empty block");
    }

    // -----------------------------------------------------------------------
    // Human renderer: path presence and match line presence
    // -----------------------------------------------------------------------

    #[test]
    fn human_mode_contains_path_and_match_line() {
        let view = one_hit_view();
        let doc = view.to_document();
        // Colour disabled: verify path text and match text appear.
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("01-analysis-baseline_v1.md"),
            "human output must contain the filename; got: {out:?}",
        );
        assert!(
            out.contains("Disulfide bond pattern looks canonical."),
            "human output must contain the matched text; got: {out:?}",
        );
    }

    #[test]
    fn human_mode_path_coloured_via_paint_path() {
        let view = one_hit_view();
        let doc = view.to_document();
        // Colour enabled: paint_path wraps in cyan (SGR 36) or LS_COLORS code.
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(
            out.contains("01-analysis-baseline_v1.md"),
            "coloured output must contain the filename; got: {out:?}",
        );
        // paint_path uses default cyan (36) when no LS_COLORS entry matches.
        assert!(
            out.contains("\x1b[36m"),
            "path must be wrapped in cyan via paint_path; got: {out:?}",
        );
    }

    #[test]
    fn human_mode_no_retired_glyph() {
        let view = one_hit_view();
        let doc = view.to_document();
        // Test with colour on to catch any inadvertent glyph insertion.
        let out = HumanRenderer::new(&color_on()).render(&doc);
        for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
            assert!(
                !out.contains(g),
                "retired glyph `{g}` must not appear in human output; got: {out:?}",
            );
        }
    }

    #[test]
    fn human_mode_empty_result_contains_no_matches() {
        let view = SearchReportsView {
            hits: Vec::new(),
            query: "needle".to_owned(),
        };
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("no matches"),
            "empty result must say 'no matches'; got: {out:?}",
        );
    }

    // -----------------------------------------------------------------------
    // LLM renderer: terse and uncoloured
    // -----------------------------------------------------------------------

    #[test]
    fn llm_mode_is_uncoloured() {
        let view = one_hit_view();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_mode_contains_match_text() {
        let view = one_hit_view();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("Disulfide"),
            "LLM output must contain the matched text; got: {out:?}",
        );
    }
}
