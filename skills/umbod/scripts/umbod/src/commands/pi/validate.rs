//! `umbod validate` — wire the validation aggregator into the CLI as a
//! pure detector.
//!
//! Prints the per-topic report and exits 1 iff any violation remains,
//! 0 when every topic is clean. Advisories (facts that are not
//! violations, e.g. a tagged cycle with no stored hash ref) are printed
//! as `note:` lines and never change the exit code. Nothing here writes
//! a project file.

use std::path::{Path, PathBuf};
use anyhow::{Context as _, Result};
use serde::Serialize;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::emit_view;
use crate::validate::{validate_project, ValidationReport};

// ---------------------------------------------------------------------------
// Typed view structs — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// One violation row inside [`ValidateReportView`].
///
/// Field names and ordering match the previous `json!{…}` payload exactly
/// so the JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct ViolationView {
    /// Topic slug the violation belongs to.
    pub topic: String,
    /// Stable kebab-case violation code (e.g. `"missing-pi-file"`).
    pub code: String,
    /// Absolute path of the offending file.
    pub file: String,
    /// 1-based line number, `null` when absent.
    pub line: Option<u32>,
    /// Human-readable diagnostic message.
    pub message: String,
}

/// One advisory row in [`ValidateView::advisories`].
#[derive(Debug, Clone, Serialize)]
pub struct AdvisoryView {
    /// Topic slug the advisory belongs to.
    pub topic: String,
    /// The fact, stated without a remedy.
    pub message: String,
}

/// Per-topic report row inside [`ValidateView`].
///
/// Field names and ordering match the previous `json!{…}` payload so the
/// JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct ValidateReportView {
    /// Topic slug.
    pub topic: String,
    /// Number of primitive checks executed for this topic.
    pub checks_run: u32,
    /// All violations for this topic (empty when clean).
    pub violations: Vec<ViolationView>,
    /// Advisory messages for this topic (empty when none); never
    /// violations.
    pub advisories: Vec<String>,
}

/// Top-level validate JSON envelope.
///
/// Key order is fixed by `serde_json::to_string_pretty`, which follows
/// struct field order.
#[derive(Debug, Clone, Serialize)]
pub struct ValidateView {
    /// Per-topic report rows (back-compat with existing consumers).
    pub reports: Vec<ValidateReportView>,
    /// Flat list of all violations across all topics.
    pub violations: Vec<ViolationView>,
    /// Total checks executed across all topics.
    pub checks_run: u64,
    /// Flat list of all advisories across all topics (empty array when
    /// none). Advisories never affect the exit code.
    pub advisories: Vec<AdvisoryView>,
}

impl ValidateView {
    /// Build a [`ValidateView`] from the aggregated reports slice.
    #[must_use]
    pub fn from_reports(reports: &[ValidationReport]) -> Self {
        let report_views: Vec<ValidateReportView> = reports
            .iter()
            .map(|r| {
                let viols: Vec<ViolationView> = r
                    .violations
                    .iter()
                    .map(|v| ViolationView {
                        topic: r.topic.clone(),
                        code: v.code.as_str().to_owned(),
                        file: v.file.display().to_string(),
                        line: v.line,
                        message: v.message.clone(),
                    })
                    .collect();
                ValidateReportView {
                    topic: r.topic.clone(),
                    // CAST: `checks_run` is `u32`; no narrowing here.
                    checks_run: r.checks_run,
                    violations: viols,
                    advisories: r.advisories.clone(),
                }
            })
            .collect();

        // CAST: `checks_run` is `u32` per field; summing into `u64` is safe —
        // widening, no truncation.
        let checks_run: u64 = reports.iter().map(|r| u64::from(r.checks_run)).sum();

        let violations_flat: Vec<ViolationView> = reports
            .iter()
            .flat_map(|r| {
                r.violations.iter().map(move |v| ViolationView {
                    topic: r.topic.clone(),
                    code: v.code.as_str().to_owned(),
                    file: v.file.display().to_string(),
                    line: v.line,
                    message: v.message.clone(),
                })
            })
            .collect();

        let advisories_flat: Vec<AdvisoryView> = reports
            .iter()
            .flat_map(|r| {
                r.advisories.iter().map(move |message| AdvisoryView {
                    topic: r.topic.clone(),
                    message: message.clone(),
                })
            })
            .collect();

        Self {
            reports: report_views,
            violations: violations_flat,
            checks_run,
            advisories: advisories_flat,
        }
    }

    /// Derive the presentation [`Document`] consumed by human and LLM renderers.
    ///
    /// Per-topic grouping: each topic is a `Section`; violations are lines with
    /// the code as `Field::Severity{severity:Bad}`, the file as `Field::Path`,
    /// the message as plain text; a clean topic shows a single `ok` line.
    /// Advisories follow as `note: ...` paragraphs and never turn a clean
    /// topic or the summary into a failure.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(Some("umbod validate".to_owned()));

        for report in &self.reports {
            let mut section_blocks: Vec<Block> = Vec::new();

            if report.violations.is_empty() {
                // Clean topic → green "clean" word.
                section_blocks.push(Block::KeyValues(vec![(
                    "status".to_owned(),
                    Field::Severity {
                        text: "clean".to_owned(),
                        severity: Severity::Ok,
                    },
                )]));
            } else {
                for v in &report.violations {
                    // violation code (Bad) + file path + message as key-values.
                    section_blocks.push(Block::KeyValues(vec![
                        (
                            "code".to_owned(),
                            Field::Severity {
                                text: v.code.clone(),
                                severity: Severity::Bad,
                            },
                        ),
                        (
                            "file".to_owned(),
                            Field::Path(PathBuf::from(&v.file)),
                        ),
                        (
                            "message".to_owned(),
                            Field::Plain(v.message.clone()),
                        ),
                    ]));
                }
            }

            for message in &report.advisories {
                section_blocks.push(Block::Paragraph(format!("note: {message}")));
            }

            let section_title = if report.violations.is_empty() {
                format!(
                    "{} ({} checks)",
                    report.topic, report.checks_run,
                )
            } else {
                format!(
                    "{} ({} violation(s) across {} checks)",
                    report.topic,
                    report.violations.len(),
                    report.checks_run,
                )
            };

            doc.push(Block::Section {
                title: section_title,
                blocks: section_blocks,
                accent: None,
            });
        }

        // Summary line as a callout.
        let total_violations: usize = self.reports.iter().map(|r| r.violations.len()).sum();
        let summary_severity = if total_violations == 0 {
            Severity::Ok
        } else {
            Severity::Bad
        };
        let summary = if self.advisories.is_empty() {
            format!(
                "{} topic(s), {} violation(s)",
                self.reports.len(),
                total_violations,
            )
        } else {
            format!(
                "{} topic(s), {} violation(s), {} advisory(ies)",
                self.reports.len(),
                total_violations,
                self.advisories.len(),
            )
        };
        doc.push(Block::Callout {
            severity: summary_severity,
            text: summary,
        });

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run the validation aggregator over `project_root`, render the report
/// to `out` in `mode`, and return the process exit code: `0` when every
/// topic is clean, `1` when any violation remains.
///
/// # Errors
///
/// Returns an error when topic enumeration or the repository probe
/// fails (a missing `__threads__/` surfaces as [`UmbodError::NotFound`]),
/// or when the report cannot be written to `out`.
pub fn run_validate_to_with_mode<W: std::io::Write>(
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<i32> {
    // Typed mapping first (`ValidateError` -> `UmbodError`, e.g. a missing
    // `__threads__/` is E_NOTFOUND/4), then the "validation failed"
    // framing as context.
    let reports = validate_project(project_root)
        .map_err(UmbodError::from)
        .with_context(|| format!("validation failed at `{}`", project_root.display()))?;

    let view = ValidateView::from_reports(&reports);
    emit_view(&view, || view.to_document(), mode, color, out)?;
    let any_violations = reports.iter().any(|r| !r.is_clean());
    Ok(if any_violations { 1 } else { 0 })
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
    use crate::validate::{ValidationReport, Violation, ViolationCode};
    use std::path::PathBuf;

    fn stub_report(topic: &str, violations: Vec<Violation>) -> ValidationReport {
        ValidationReport {
            topic: topic.to_owned(),
            violations,
            checks_run: 7,
            advisories: Vec::new(),
        }
    }

    fn stub_report_with_advisory(topic: &str, message: &str) -> ValidationReport {
        ValidationReport {
            advisories: vec![message.to_owned()],
            ..stub_report(topic, vec![])
        }
    }

    fn stub_violation(code: ViolationCode, file: &str) -> Violation {
        Violation {
            file: PathBuf::from(file),
            line: None,
            code,
            message: format!("synthetic violation for {}", code.as_str()),
        }
    }

    // --- ValidateView ---

    #[test]
    fn validate_view_clean_report_has_zero_violations() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateView::from_reports(&reports);
        assert_eq!(view.reports.len(), 1);
        assert_eq!(view.reports[0].topic, "alpha");
        assert_eq!(view.reports[0].checks_run, 7);
        assert!(view.reports[0].violations.is_empty());
        assert!(view.violations.is_empty());
        assert_eq!(view.checks_run, 7);
    }

    #[test]
    fn validate_view_violation_fields_preserved() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateView::from_reports(&reports);
        assert_eq!(view.violations.len(), 1);
        assert_eq!(view.violations[0].code, "missing-pi-file");
        assert_eq!(view.violations[0].topic, "alpha");
        assert!(view.violations[0].file.ends_with("INBOX.md"));
        assert!(view.violations[0].line.is_none());
    }

    #[test]
    fn validate_view_checks_run_sums_across_reports() {
        let reports = vec![
            stub_report("alpha", vec![]),
            stub_report("beta", vec![]),
        ];
        let view = ValidateView::from_reports(&reports);
        assert_eq!(view.checks_run, 14);
    }

    #[test]
    fn validate_view_json_has_required_keys() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateView::from_reports(&reports);
        let json = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["reports"].is_array(), "must have reports array");
        assert!(parsed["violations"].is_array(), "must have violations array");
        assert!(parsed["checks_run"].is_number(), "must have checks_run");
        assert_eq!(
            parsed["advisories"],
            serde_json::json!([]),
            "advisories is an empty array when there are none"
        );
        assert_eq!(parsed["reports"][0]["advisories"], serde_json::json!([]));
    }

    #[test]
    fn validate_view_advisories_are_flat_and_per_report_and_not_violations() {
        let reports = vec![
            stub_report_with_advisory("alpha", "fact one"),
            stub_report("beta", vec![]),
        ];
        let view = ValidateView::from_reports(&reports);
        assert!(view.violations.is_empty(), "an advisory is not a violation");
        assert_eq!(view.advisories.len(), 1);
        assert_eq!(view.advisories[0].topic, "alpha");
        assert_eq!(view.advisories[0].message, "fact one");
        assert_eq!(view.reports[0].advisories, vec!["fact one".to_owned()]);
        assert!(view.reports[1].advisories.is_empty());
    }

    #[test]
    fn validate_view_advisory_renders_note_line_and_keeps_topic_clean() {
        let reports = vec![stub_report_with_advisory("alpha", "fact one")];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        let color = crate::ux::color::ColorConfig::disabled();
        let human = HumanRenderer::new(&color).render(&doc);
        assert!(human.contains("note: fact one"), "human: {human}");
        assert!(human.contains("clean"), "topic stays clean: {human}");
        assert!(human.contains("1 advisory(ies)"), "summary counts it: {human}");
        let llm = LlmRenderer::new().render(&doc);
        assert!(llm.contains("note: fact one"), "llm: {llm}");
        // The summary callout stays Ok-severity: advisories never fail.
        let Some(Block::Callout { severity, .. }) = doc.blocks.last() else {
            panic!("summary callout must be last");
        };
        assert_eq!(*severity, Severity::Ok);
    }

    #[test]
    fn validate_view_to_document_has_section_per_topic() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![
            stub_report("alpha", vec![v]),
            stub_report("beta", vec![]),
        ];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert_eq!(section_count, 2, "one section per topic");
    }

    #[test]
    fn validate_view_to_document_clean_topic_has_ok_severity() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        // The first section must contain a KeyValues with Severity::Ok.
        if let Some(Block::Section { blocks, .. }) = doc.blocks.first() {
            let has_ok = blocks.iter().any(|b| {
                if let Block::KeyValues(pairs) = b {
                    pairs.iter().any(|(_, f)| {
                        matches!(
                            f,
                            Field::Severity {
                                severity: Severity::Ok,
                                ..
                            }
                        )
                    })
                } else {
                    false
                }
            });
            assert!(has_ok, "clean topic section must contain Severity::Ok field");
        } else {
            panic!("expected a Section block");
        }
    }

    #[test]
    fn validate_view_to_document_violation_has_bad_severity() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        if let Some(Block::Section { blocks, .. }) = doc.blocks.first() {
            let has_bad = blocks.iter().any(|b| {
                if let Block::KeyValues(pairs) = b {
                    pairs.iter().any(|(_, f)| {
                        matches!(
                            f,
                            Field::Severity {
                                severity: Severity::Bad,
                                ..
                            }
                        )
                    })
                } else {
                    false
                }
            });
            assert!(has_bad, "violation section must contain Severity::Bad field");
        } else {
            panic!("expected a Section block");
        }
    }

    // --- LLM output ---

    #[test]
    fn validate_view_llm_output_is_uncoloured() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must have no ANSI escapes; got: {out:?}"
        );
    }

    #[test]
    fn validate_view_llm_output_contains_topic_and_code() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("alpha"), "LLM output must contain topic slug");
        assert!(
            out.contains("missing-pi-file"),
            "LLM output must contain violation code"
        );
    }

    // --- No retired glyphs in human output ---

    #[test]
    fn validate_view_human_no_retired_glyph() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateView::from_reports(&reports);
        let doc = view.to_document();
        let color = crate::ux::color::ColorConfig::disabled();
        let out = HumanRenderer::new(&color).render(&doc);
        for &glyph in RETIRED_GLYPHS {
            assert!(
                !out.contains(glyph),
                "retired glyph `{glyph}` must not appear in human output"
            );
        }
    }

}
