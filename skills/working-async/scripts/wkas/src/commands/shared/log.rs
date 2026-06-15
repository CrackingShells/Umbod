//! `wkas log <topic> [--cycle N]` — render cycle HANDOFF + WORKLOG.
//!
//! Without `--cycle`, lists every cycle on disk with a one-line
//! summary (taken from the HANDOFF body's first non-empty line).
//! With `--cycle N`, prints the full HANDOFF.md + WORKLOG.md for
//! cycle `N`.
//!
//! ## Architecture
//!
//! One [`LogView`] is the single data source for all three output
//! modes: JSON serialises it directly via `serde`, human and LLM
//! faces are derived from [`LogView::to_document`] and passed to
//! [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::{cycle_dir_path, validate_handoff, HandoffFrontmatter};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// LogView — the single source of truth
// ---------------------------------------------------------------------------

/// JSON-serialisable frontmatter sub-object inside a log view.
///
/// Field names and order reproduce the previous [`serde_json::json!`]
/// payload so the JSON contract is byte-stable for any existing consumer.
#[derive(Debug, Clone, Serialize)]
pub struct LogFrontmatterView {
    /// Cycle number.
    pub cycle: u32,
    /// Topic slug.
    pub topic: String,
    /// Artifact paths produced this cycle.
    pub artifacts: Vec<String>,
    /// `__roadmap__/` references touched this cycle.
    pub roadmap_refs: Vec<String>,
    /// Next-cycle decision pointer.
    pub next_decision: String,
    /// Cycle outcome label (e.g. `"open"`, `"proposed-resolution"`).
    pub outcome: String,
}

/// One row in the index view.
///
/// Field names match the previous inline `json!` shape (`cycle`,
/// `frontmatter`, `summary`) so no JSON consumer is broken.
#[derive(Debug, Clone, Serialize)]
pub struct LogCycleView {
    /// Cycle number.
    pub cycle: u32,
    /// Parsed frontmatter, `null` when HANDOFF.md is absent or invalid.
    pub frontmatter: Option<LogFrontmatterView>,
    /// One-line summary (first non-empty, non-heading body line).
    pub summary: String,
}

/// Typed view of a `wkas log` result — either a single-cycle detail or
/// a full-topic index.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`LogView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`LogView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum LogView {
    /// Single-cycle detail: `{topic, cycle, handoff, worklog, frontmatter}`.
    Single {
        /// Topic slug.
        topic: String,
        /// Cycle number.
        cycle: u32,
        /// Full text of HANDOFF.md (empty when absent).
        handoff: String,
        /// Full text of WORKLOG.md (empty when absent).
        worklog: String,
        /// Parsed frontmatter, `null` when HANDOFF.md is absent or invalid.
        frontmatter: Option<LogFrontmatterView>,
    },
    /// Index of all cycles: `{topic, cycles[{cycle, frontmatter, summary}]}`.
    Index {
        /// Topic slug.
        topic: String,
        /// One entry per cycle directory on disk, sorted ascending.
        cycles: Vec<LogCycleView>,
    },
}

impl LogView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        match self {
            LogView::Single {
                topic,
                cycle,
                handoff,
                worklog,
                ..
            } => {
                let title = format!("{topic} cycle-{cycle:03}");
                let mut doc = Document::new(Some(title));

                // Section: HANDOFF.md — title kept as "HANDOFF.md" to
                // remain consistent with the existing integration test
                // contract (`out.contains("HANDOFF.md")`).
                doc.push(Block::Section {
                    title: "HANDOFF.md".to_owned(),
                    blocks: vec![if handoff.trim().is_empty() {
                        Block::Empty("(none)".to_owned())
                    } else {
                        Block::Markdown(handoff.clone())
                    }],
                    accent: None,
                });

                // Section: WORKLOG.md
                doc.push(Block::Section {
                    title: "WORKLOG.md".to_owned(),
                    blocks: vec![if worklog.trim().is_empty() {
                        Block::Empty("(none)".to_owned())
                    } else {
                        Block::Markdown(worklog.clone())
                    }],
                    accent: None,
                });

                doc
            }

            LogView::Index { topic, cycles } => {
                let title = format!("{topic} — cycle index ({} cycles)", cycles.len());
                let mut doc = Document::new(Some(title));

                if cycles.is_empty() {
                    doc.push(Block::Empty("(no cycles yet)".to_owned()));
                    return doc;
                }

                // Table: cycle / outcome / summary
                let headers = vec![
                    "cycle".to_owned(),
                    "outcome".to_owned(),
                    "summary".to_owned(),
                ];
                let rows: Vec<Vec<Field>> = cycles
                    .iter()
                    .map(|c| {
                        let outcome_str = c
                            .frontmatter
                            .as_ref()
                            .map(|f| f.outcome.clone())
                            .unwrap_or_else(|| "?".to_owned());
                        vec![
                            Field::Plain(format!("cycle-{:03}", c.cycle)),
                            // INDEX: outcome column rendered via Field::Outcome for
                            // canonical colour; human renderer calls paint_outcome.
                            Field::Outcome(outcome_str),
                            Field::Plain(c.summary.clone()),
                        ]
                    })
                    .collect();

                doc.push(Block::Table { headers, rows });
                doc
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run `wkas log`, writing to stdout.
///
/// # Errors
///
/// - [`anyhow::Error`] when topic enumeration fails, the topic is not
///   found, or the requested cycle directory does not exist.
pub fn run_log(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_log_to_writer(project_root, topic_slug, cycle, mode, color, &mut stdout)
}

/// Same as [`run_log`] but accepts `json_mode: bool` for backward
/// compatibility with existing integration tests.
///
/// `true` → [`OutputMode::Json`]; `false` → [`OutputMode::Human`]
/// with colour disabled (no TTY context is available here).
/// Tests that need LLM mode or a live [`ColorConfig`] should use
/// [`run_log_with_mode`] directly.
///
/// # Errors
///
/// See [`run_log`]. Additionally returns I/O errors from `out`.
// Exposed as `pub` for integration tests that import it from the lib;
// the binary shim calls `run_log` instead, so the binary sees this as
// dead code even though integration tests consume it through the lib.
#[allow(dead_code)]
pub fn run_log_to<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    let mode = if json_mode {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let color = ColorConfig::disabled();
    run_log_to_writer(project_root, topic_slug, cycle, mode, &color, out)
}

/// Same as [`run_log`] but writes into the supplied writer and accepts
/// an explicit [`OutputMode`] and [`ColorConfig`].
///
/// This is the primary entry point for tests that need to control the
/// output mode (e.g. LLM mode tests).
///
/// # Errors
///
/// See [`run_log`]. Additionally returns I/O errors from `out`.
// Exposed as `pub` for integration tests that need all three modes.
#[allow(dead_code)]
pub fn run_log_with_mode<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    run_log_to_writer(project_root, topic_slug, cycle, mode, color, out)
}

/// Internal implementation shared by all public entry points.
fn run_log_to_writer<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| {
            format!(
                "failed to enumerate topics under `{}`",
                project_root.display()
            )
        })?;
    let topic = topics
        .iter()
        .find(|t| t.slug == topic_slug)
        .ok_or_else(|| anyhow!("topic `{topic_slug}` not found under __threads__/"))?;

    let view = match cycle {
        Some(n) => build_single_view(topic, n)?,
        None => build_index_view(topic),
    };

    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view).unwrap_or_else(|_| "{}".to_owned()),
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

/// Build a [`LogView::Single`] for cycle `n` of `topic`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when the cycle directory does not exist.
fn build_single_view(topic: &Topic, n: u32) -> Result<LogView> {
    let dir = cycle_dir_path(topic, n);
    if !dir.is_dir() {
        return Err(anyhow!(
            "cycle `cycle-{n:03}` not found for topic `{}`",
            topic.slug,
        ));
    }
    let handoff_path = dir.join("HANDOFF.md");
    let worklog_path = dir.join("WORKLOG.md");
    let handoff = fs::read_to_string(&handoff_path).unwrap_or_default();
    let worklog = fs::read_to_string(&worklog_path).unwrap_or_default();
    let fm = validate_handoff(&handoff_path)
        .ok()
        .map(|f| handoff_fm_view(&f));

    Ok(LogView::Single {
        topic: topic.slug.clone(),
        cycle: n,
        handoff,
        worklog,
        frontmatter: fm,
    })
}

/// Build a [`LogView::Index`] for all cycles of `topic`.
fn build_index_view(topic: &Topic) -> LogView {
    let mut cycles: Vec<u32> = match fs::read_dir(&topic.cycles_dir) {
        Ok(it) => it
            .flatten()
            .filter_map(|e| {
                // BORROW: file_name is OsString owned by the iterator.
                e.file_name()
                    .to_str()
                    .and_then(|s| s.strip_prefix("cycle-").map(str::to_owned))
                    .and_then(|n| n.parse::<u32>().ok())
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    cycles.sort_unstable();

    let cycle_views: Vec<LogCycleView> = cycles
        .into_iter()
        .map(|n| {
            let dir = cycle_dir_path(topic, n);
            let handoff_path = dir.join("HANDOFF.md");
            let fm = validate_handoff(&handoff_path)
                .ok()
                .map(|f| handoff_fm_view(&f));
            let summary = handoff_first_line_summary(&handoff_path);
            LogCycleView {
                cycle: n,
                frontmatter: fm,
                summary,
            }
        })
        .collect();

    LogView::Index {
        topic: topic.slug.clone(),
        cycles: cycle_views,
    }
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// Convert a [`HandoffFrontmatter`] into the serialisable
/// [`LogFrontmatterView`] row.
///
/// Replaces the previous `handoff_fm_json` helper that returned a raw
/// [`serde_json::Value`]; the typed view lets serde drive serialisation
/// deterministically instead of constructing the JSON manually.
fn handoff_fm_view(fm: &HandoffFrontmatter) -> LogFrontmatterView {
    LogFrontmatterView {
        cycle: fm.cycle,
        topic: fm.topic.clone(),
        artifacts: fm.artifacts.clone(),
        roadmap_refs: fm.roadmap_refs.clone(),
        next_decision: fm.next_decision.clone(),
        outcome: outcome_label(fm).to_owned(),
    }
}

/// Map a [`HandoffFrontmatter`] outcome to its canonical string label.
fn outcome_label(fm: &HandoffFrontmatter) -> &'static str {
    match fm.outcome {
        crate::cli::CycleOutcome::Open => "open",
        crate::cli::CycleOutcome::ProposedResolution => "proposed-resolution",
        crate::cli::CycleOutcome::BlockedOnQuestions => "blocked-on-questions",
        crate::cli::CycleOutcome::Escalated => "escalated",
    }
}

/// Extract the first non-empty, non-heading body line from a HANDOFF.md,
/// skipping the YAML frontmatter block.
fn handoff_first_line_summary(path: &Path) -> String {
    let body = fs::read_to_string(path).unwrap_or_default();
    // Skip frontmatter; first non-empty line *after* the closing fence
    // is the summary. Fall back to the first non-empty line of the
    // whole file if the framing is malformed.
    let mut in_frontmatter = false;
    let mut seen_open = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            if !seen_open {
                seen_open = true;
                in_frontmatter = true;
                continue;
            }
            in_frontmatter = false;
            continue;
        }
        if in_frontmatter {
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            return trimmed.to_owned();
        }
    }
    String::new()
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::detect_for_writer;

    fn color_on() -> ColorConfig {
        detect_for_writer(false, true)
    }

    fn minimal_fm_view(n: u32, outcome: &str) -> LogFrontmatterView {
        LogFrontmatterView {
            cycle: n,
            topic: "test-topic".to_owned(),
            artifacts: vec![],
            roadmap_refs: vec![],
            next_decision: "decide-next".to_owned(),
            outcome: outcome.to_owned(),
        }
    }

    fn single_view() -> LogView {
        LogView::Single {
            topic: "test-topic".to_owned(),
            cycle: 7,
            handoff: "handoff body text\n".to_owned(),
            worklog: "worklog body text\n".to_owned(),
            frontmatter: Some(minimal_fm_view(7, "open")),
        }
    }

    fn index_view() -> LogView {
        LogView::Index {
            topic: "test-topic".to_owned(),
            cycles: vec![
                LogCycleView {
                    cycle: 1,
                    frontmatter: Some(minimal_fm_view(1, "open")),
                    summary: "first cycle summary".to_owned(),
                },
                LogCycleView {
                    cycle: 2,
                    frontmatter: Some(minimal_fm_view(2, "proposed-resolution")),
                    summary: "second cycle summary".to_owned(),
                },
            ],
        }
    }

    // -----------------------------------------------------------------------
    // JSON: both shapes are byte-stable
    // -----------------------------------------------------------------------

    #[test]
    fn json_single_has_required_keys() {
        let view = single_view();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["topic"], "test-topic");
        assert_eq!(parsed["cycle"], 7);
        assert!(parsed["handoff"].is_string());
        assert!(parsed["worklog"].is_string());
        assert!(parsed["frontmatter"].is_object());
        assert_eq!(parsed["frontmatter"]["outcome"], "open");
    }

    #[test]
    fn json_index_has_required_keys() {
        let view = index_view();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["topic"], "test-topic");
        let cycles = parsed["cycles"].as_array().unwrap();
        assert_eq!(cycles.len(), 2);
        assert_eq!(cycles[0]["cycle"], 1);
        assert_eq!(cycles[0]["frontmatter"]["outcome"], "open");
        assert_eq!(cycles[1]["frontmatter"]["outcome"], "proposed-resolution");
        assert!(cycles[0]["summary"].is_string());
    }

    // -----------------------------------------------------------------------
    // to_document: structural shape
    // -----------------------------------------------------------------------

    #[test]
    fn single_to_document_title_contains_cycle() {
        let view = single_view();
        let doc = view.to_document();
        assert_eq!(
            doc.title.as_deref(),
            Some("test-topic cycle-007"),
            "title must include topic and zero-padded cycle",
        );
    }

    #[test]
    fn single_to_document_has_handoff_and_worklog_sections() {
        let view = single_view();
        let doc = view.to_document();
        let section_titles: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Section { title, .. } = b {
                    Some(title.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert!(
            section_titles.contains(&"HANDOFF.md"),
            "must have HANDOFF.md section; got {section_titles:?}",
        );
        assert!(
            section_titles.contains(&"WORKLOG.md"),
            "must have WORKLOG.md section; got {section_titles:?}",
        );
    }

    #[test]
    fn index_to_document_title_contains_cycle_index() {
        let view = index_view();
        let doc = view.to_document();
        let title = doc.title.as_deref().unwrap_or("");
        assert!(
            title.contains("cycle index"),
            "index title must contain 'cycle index'; got: {title:?}",
        );
    }

    #[test]
    fn index_to_document_has_table_with_outcome() {
        let view = index_view();
        let doc = view.to_document();
        let has_table = doc.blocks.iter().any(|b| matches!(b, Block::Table { .. }));
        assert!(has_table, "index document must contain a Table block");
        if let Some(Block::Table { rows, .. }) = doc.blocks.iter().find(|b| matches!(b, Block::Table { .. })) {
            let has_outcome_field = rows.iter().flatten().any(|f| matches!(f, Field::Outcome(_)));
            assert!(
                has_outcome_field,
                "table must contain at least one Field::Outcome cell",
            );
        }
    }

    #[test]
    fn index_empty_produces_empty_block() {
        let view = LogView::Index {
            topic: "empty-topic".to_owned(),
            cycles: vec![],
        };
        let doc = view.to_document();
        let has_empty = doc.blocks.iter().any(|b| matches!(b, Block::Empty(_)));
        assert!(has_empty, "empty index must produce an Empty block");
    }

    // -----------------------------------------------------------------------
    // Human renderer: cycle heading and outcome word present; no retired glyph
    // -----------------------------------------------------------------------

    #[test]
    fn human_single_contains_cycle_heading() {
        let view = single_view();
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("cycle-007"),
            "human single output must contain cycle-007; got: {out:?}",
        );
        assert!(
            out.contains("handoff body text"),
            "human single output must contain handoff text; got: {out:?}",
        );
    }

    #[test]
    fn human_index_contains_outcome_word() {
        let view = index_view();
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("open"),
            "human index must contain 'open' outcome; got: {out:?}",
        );
        assert!(
            out.contains("proposed-resolution"),
            "human index must contain 'proposed-resolution'; got: {out:?}",
        );
    }

    #[test]
    fn human_no_retired_glyph() {
        for view in [single_view(), index_view()] {
            let doc = view.to_document();
            let out = HumanRenderer::new(&color_on()).render(&doc);
            for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
                assert!(
                    !out.contains(g),
                    "retired glyph `{g}` must not appear in human output; got: {out:?}",
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // LLM renderer: terse and uncoloured
    // -----------------------------------------------------------------------

    #[test]
    fn llm_single_is_uncoloured() {
        let view = single_view();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must contain no ANSI escapes; got: {out:?}",
        );
    }

    #[test]
    fn llm_single_contains_handoff_text() {
        let view = single_view();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("handoff body text"),
            "LLM output must contain handoff text; got: {out:?}",
        );
    }

    #[test]
    fn llm_index_is_uncoloured() {
        let view = index_view();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM index output must contain no ANSI escapes; got: {out:?}",
        );
    }
}
