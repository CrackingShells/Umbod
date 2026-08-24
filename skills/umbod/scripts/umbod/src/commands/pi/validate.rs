//! `umbod validate [--fix --confirm]` — wire the validation aggregator
//! and the constrained `--fix` repair surface into the CLI.
//!
//! Behaviour matrix (per the leaf spec / R01 §"--fix is intentionally
//! narrow"):
//!
//! | `fix` | `confirm` | Behaviour                                         | Exit |
//! |-------|-----------|---------------------------------------------------|------|
//! | false | *         | Print report; exit 1 iff any violations remain.   | 0/1  |
//! | true  | false     | Print dry-run plan (no writes); exit 0.           | 0    |
//! | true  | true      | Apply fixes, print summary; exit 0.               | 0    |

use std::path::{Path, PathBuf};
use anyhow::{anyhow, Context as _, Result};
use serde::Serialize;

use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;
use crate::validate::{fix_violations, validate_project, FixSummary, ValidationReport};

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

/// Per-topic report row inside [`ValidateNoFixView`].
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
}

/// Top-level no-fix validate JSON envelope.
///
/// Matches the shape produced by the previous `render_no_fix_json` helper
/// byte-for-byte (key order is fixed by `serde_json::to_string_pretty` which
/// follows struct field order).
#[derive(Debug, Clone, Serialize)]
pub struct ValidateNoFixView {
    /// Per-topic report rows (back-compat with existing consumers).
    pub reports: Vec<ValidateReportView>,
    /// Flat list of all violations across all topics.
    pub violations: Vec<ViolationView>,
    /// Total checks executed across all topics.
    pub checks_run: u64,
}

impl ValidateNoFixView {
    /// Build a [`ValidateNoFixView`] from the aggregated reports slice.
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

        Self {
            reports: report_views,
            violations: violations_flat,
            checks_run,
        }
    }

    /// Derive the presentation [`Document`] consumed by human and LLM renderers.
    ///
    /// Per-topic grouping: each topic is a `Section`; violations are lines with
    /// the code as `Field::Severity{severity:Bad}`, the file as `Field::Path`,
    /// the message as plain text; a clean topic shows a single `ok` line.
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
        doc.push(Block::Callout {
            severity: summary_severity,
            text: format!(
                "{} topic(s), {} violation(s)",
                self.reports.len(),
                total_violations,
            ),
        });

        doc
    }
}

/// One fix-applied row inside [`ValidateFixView`].
///
/// Field names and ordering match the previous `json!{…}` payload so the
/// JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct FixAppliedView {
    /// Violation code that triggered the fix.
    pub code: String,
    /// Absolute path of the file that was (or would be) written.
    pub file: String,
    /// Short description of the change.
    pub change: String,
}

/// One fix-skipped row inside [`ValidateFixView`].
///
/// Field names and ordering match the previous `json!{…}` payload.
#[derive(Debug, Clone, Serialize)]
pub struct FixSkippedView {
    /// Violation code that was declined.
    pub code: String,
    /// Absolute path of the file that was not modified.
    pub file: String,
    /// Reason the fixer chose not to act.
    pub reason: String,
}

/// Per-topic report row inside [`ValidateFixView`] (same inner shape as
/// [`ValidateReportView`] but violations carry no `topic` field — matches the
/// previous `render_fix_summary_json` shape).
#[derive(Debug, Clone, Serialize)]
pub struct FixReportView {
    /// Topic slug.
    pub topic: String,
    /// Number of primitive checks executed.
    pub checks_run: u32,
    /// Violations found for this topic.
    pub violations: Vec<FixViolationView>,
}

/// Violation row inside [`FixReportView`] — no `topic` field (matches the
/// previous `render_fix_summary_json` inner shape exactly).
#[derive(Debug, Clone, Serialize)]
pub struct FixViolationView {
    /// Stable kebab-case violation code.
    pub code: String,
    /// Absolute path of the offending file.
    pub file: String,
    /// 1-based line number, `null` when absent.
    pub line: Option<u32>,
    /// Human-readable diagnostic message.
    pub message: String,
}

/// Top-level fix-summary JSON envelope.
///
/// Matches the shape produced by the previous `render_fix_summary_json`
/// helper byte-for-byte.
#[derive(Debug, Clone, Serialize)]
pub struct ValidateFixView {
    /// Per-topic validation reports (violations found before fixing).
    pub reports: Vec<FixReportView>,
    /// Fixes applied (or planned in dry-run).
    pub fixes_applied: Vec<FixAppliedView>,
    /// Violations that were skipped (never auto-fixed).
    pub fixes_skipped: Vec<FixSkippedView>,
    /// `true` iff `--confirm` was NOT passed.
    pub dry_run: bool,
}

impl ValidateFixView {
    /// Build a [`ValidateFixView`] from reports and the fix summary.
    #[must_use]
    pub fn from_reports_and_summary(
        reports: &[ValidationReport],
        summary: &FixSummary,
    ) -> Self {
        let report_views: Vec<FixReportView> = reports
            .iter()
            .map(|r| {
                let viols: Vec<FixViolationView> = r
                    .violations
                    .iter()
                    .map(|v| FixViolationView {
                        code: v.code.as_str().to_owned(),
                        file: v.file.display().to_string(),
                        line: v.line,
                        message: v.message.clone(),
                    })
                    .collect();
                FixReportView {
                    topic: r.topic.clone(),
                    checks_run: r.checks_run,
                    violations: viols,
                }
            })
            .collect();

        let applied: Vec<FixAppliedView> = summary
            .fixes_applied
            .iter()
            .map(|f| FixAppliedView {
                code: f.code.as_str().to_owned(),
                file: f.file.display().to_string(),
                change: f.change.clone(),
            })
            .collect();

        let skipped: Vec<FixSkippedView> = summary
            .fixes_skipped
            .iter()
            .map(|s| FixSkippedView {
                code: s.code.as_str().to_owned(),
                file: s.file.display().to_string(),
                reason: s.reason.clone(),
            })
            .collect();

        Self {
            reports: report_views,
            fixes_applied: applied,
            fixes_skipped: skipped,
            dry_run: summary.dry_run,
        }
    }

    /// Derive the presentation [`Document`] for human/LLM rendering.
    ///
    /// Dry-run shows the plan (applied=`Severity::Ok` word, skipped=`Severity::Warn`);
    /// live mode shows applied fixes with `Severity::Ok` and skipped with
    /// `Severity::Warn`.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(Some("umbod validate --fix".to_owned()));

        if self.dry_run {
            doc.push(Block::Callout {
                severity: Severity::Warn,
                text: "dry-run — pass --confirm to apply".to_owned(),
            });
        }

        if !self.fixes_applied.is_empty() {
            let verb = if self.dry_run { "would fix" } else { "fixed" };
            let applied_blocks: Vec<Block> = self
                .fixes_applied
                .iter()
                .map(|f| {
                    Block::KeyValues(vec![
                        (
                            verb.to_owned(),
                            Field::Severity {
                                text: f.code.clone(),
                                severity: Severity::Ok,
                            },
                        ),
                        ("file".to_owned(), Field::Path(PathBuf::from(&f.file))),
                        ("change".to_owned(), Field::Plain(f.change.clone())),
                    ])
                })
                .collect();
            doc.push(Block::Section {
                title: format!("Applied ({} fix(es))", self.fixes_applied.len()),
                blocks: applied_blocks,
                accent: None,
            });
        }

        if !self.fixes_skipped.is_empty() {
            let skipped_blocks: Vec<Block> = self
                .fixes_skipped
                .iter()
                .map(|s| {
                    Block::KeyValues(vec![
                        (
                            "skip".to_owned(),
                            Field::Severity {
                                text: s.code.clone(),
                                severity: Severity::Warn,
                            },
                        ),
                        ("file".to_owned(), Field::Path(PathBuf::from(&s.file))),
                        ("reason".to_owned(), Field::Plain(s.reason.clone())),
                    ])
                })
                .collect();
            doc.push(Block::Section {
                title: format!("Skipped ({} violation(s))", self.fixes_skipped.len()),
                blocks: skipped_blocks,
                accent: None,
            });
        }

        if self.fixes_applied.is_empty() && self.fixes_skipped.is_empty() {
            doc.push(Block::Empty("nothing to fix".to_owned()));
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Full-featured implementation accepting an explicit [`OutputMode`] and
/// [`ColorConfig`]. Used by the CLI dispatcher (via [`run_validate`]) and
/// future tests that want to exercise LLM output.
///
/// # Errors
///
/// See [`run_validate`].
pub fn run_validate_to_with_mode<W: std::io::Write>(
    project_root: &Path,
    fix: bool,
    confirm: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<i32> {
    let reports = validate_project(project_root)
        .with_context(|| format!("validation failed at `{}`", project_root.display()))?;

    if !fix {
        // Pure report; no fix path.
        let view = ValidateNoFixView::from_reports(&reports);
        match mode {
            OutputMode::Json => {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&view)
                        .unwrap_or_else(|_| "{}".to_owned()),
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
        let any_violations = reports.iter().any(|r| !r.is_clean());
        return Ok(if any_violations { 1 } else { 0 });
    }

    // Fix path: dry-run unless `--confirm`.
    let summary = fix_violations(&reports, confirm)
        .map_err(|e| anyhow!("fix planning failed: {e}"))?;

    let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view)
                    .unwrap_or_else(|_| "{}".to_owned()),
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
    Ok(0)
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::render::doc::RETIRED_GLYPHS;
    use crate::validate::{FixApplied, FixSkipped, ValidationReport, Violation, ViolationCode};
    use std::path::PathBuf;

    fn stub_report(topic: &str, violations: Vec<Violation>) -> ValidationReport {
        ValidationReport {
            topic: topic.to_owned(),
            violations,
            checks_run: 7,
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

    // --- ValidateNoFixView ---

    #[test]
    fn no_fix_view_clean_report_has_zero_violations() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateNoFixView::from_reports(&reports);
        assert_eq!(view.reports.len(), 1);
        assert_eq!(view.reports[0].topic, "alpha");
        assert_eq!(view.reports[0].checks_run, 7);
        assert!(view.reports[0].violations.is_empty());
        assert!(view.violations.is_empty());
        assert_eq!(view.checks_run, 7);
    }

    #[test]
    fn no_fix_view_violation_fields_preserved() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateNoFixView::from_reports(&reports);
        assert_eq!(view.violations.len(), 1);
        assert_eq!(view.violations[0].code, "missing-pi-file");
        assert_eq!(view.violations[0].topic, "alpha");
        assert!(view.violations[0].file.ends_with("INBOX.md"));
        assert!(view.violations[0].line.is_none());
    }

    #[test]
    fn no_fix_view_checks_run_sums_across_reports() {
        let reports = vec![
            stub_report("alpha", vec![]),
            stub_report("beta", vec![]),
        ];
        let view = ValidateNoFixView::from_reports(&reports);
        assert_eq!(view.checks_run, 14);
    }

    #[test]
    fn no_fix_view_json_has_required_keys() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateNoFixView::from_reports(&reports);
        let json = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["reports"].is_array(), "must have reports array");
        assert!(parsed["violations"].is_array(), "must have violations array");
        assert!(parsed["checks_run"].is_number(), "must have checks_run");
    }

    #[test]
    fn no_fix_view_to_document_has_section_per_topic() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![
            stub_report("alpha", vec![v]),
            stub_report("beta", vec![]),
        ];
        let view = ValidateNoFixView::from_reports(&reports);
        let doc = view.to_document();
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert_eq!(section_count, 2, "one section per topic");
    }

    #[test]
    fn no_fix_view_to_document_clean_topic_has_ok_severity() {
        let reports = vec![stub_report("alpha", vec![])];
        let view = ValidateNoFixView::from_reports(&reports);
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
    fn no_fix_view_to_document_violation_has_bad_severity() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateNoFixView::from_reports(&reports);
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

    // --- ValidateFixView ---

    #[test]
    fn fix_view_dry_run_true_when_confirm_false() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![],
            dry_run: true,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        assert!(view.dry_run);
    }

    #[test]
    fn fix_view_applied_and_skipped_fields_preserved() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![FixApplied {
                file: PathBuf::from("/tmp/INBOX.md"),
                code: ViolationCode::MissingPiFile,
                change: "created".to_owned(),
            }],
            fixes_skipped: vec![FixSkipped {
                file: PathBuf::from("/tmp/INTENT.md"),
                code: ViolationCode::IntentMissing,
                reason: "PI-authored".to_owned(),
            }],
            dry_run: false,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        assert_eq!(view.fixes_applied.len(), 1);
        assert_eq!(view.fixes_applied[0].code, "missing-pi-file");
        assert_eq!(view.fixes_skipped.len(), 1);
        assert_eq!(view.fixes_skipped[0].code, "intent-missing");
    }

    #[test]
    fn fix_view_json_has_required_keys() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![],
            dry_run: true,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let json = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["reports"].is_array());
        assert!(parsed["fixes_applied"].is_array());
        assert!(parsed["fixes_skipped"].is_array());
        assert!(parsed["dry_run"].is_boolean());
    }

    #[test]
    fn fix_view_to_document_dry_run_has_warn_callout() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![],
            dry_run: true,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let doc = view.to_document();
        let has_warn = doc.blocks.iter().any(|b| {
            matches!(
                b,
                Block::Callout {
                    severity: Severity::Warn,
                    ..
                }
            )
        });
        assert!(has_warn, "dry-run must emit a Warn callout");
    }

    #[test]
    fn fix_view_to_document_applied_has_ok_severity() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![FixApplied {
                file: PathBuf::from("/tmp/INBOX.md"),
                code: ViolationCode::MissingPiFile,
                change: "created".to_owned(),
            }],
            fixes_skipped: vec![],
            dry_run: false,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let doc = view.to_document();
        let has_ok = doc.blocks.iter().any(|b| {
            if let Block::Section { blocks, .. } = b {
                blocks.iter().any(|inner| {
                    if let Block::KeyValues(pairs) = inner {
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
                })
            } else {
                false
            }
        });
        assert!(has_ok, "applied fix must have Severity::Ok field");
    }

    #[test]
    fn fix_view_to_document_skipped_has_warn_severity() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![FixSkipped {
                file: PathBuf::from("/tmp/INTENT.md"),
                code: ViolationCode::IntentMissing,
                reason: "PI-authored".to_owned(),
            }],
            dry_run: false,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let doc = view.to_document();
        let has_warn = doc.blocks.iter().any(|b| {
            if let Block::Section { blocks, .. } = b {
                blocks.iter().any(|inner| {
                    if let Block::KeyValues(pairs) = inner {
                        pairs.iter().any(|(_, f)| {
                            matches!(
                                f,
                                Field::Severity {
                                    severity: Severity::Warn,
                                    ..
                                }
                            )
                        })
                    } else {
                        false
                    }
                })
            } else {
                false
            }
        });
        assert!(has_warn, "skipped fix must have Severity::Warn field");
    }

    // --- LLM output ---

    #[test]
    fn no_fix_view_llm_output_is_uncoloured() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateNoFixView::from_reports(&reports);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must have no ANSI escapes; got: {out:?}"
        );
    }

    #[test]
    fn fix_view_llm_output_is_uncoloured() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![],
            dry_run: true,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must have no ANSI escapes; got: {out:?}"
        );
    }

    #[test]
    fn no_fix_view_llm_output_contains_topic_and_code() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateNoFixView::from_reports(&reports);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("alpha"), "LLM output must contain topic slug");
        assert!(
            out.contains("missing-pi-file"),
            "LLM output must contain violation code"
        );
    }

    #[test]
    fn fix_view_llm_output_contains_dry_run_and_no_retired_glyph() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![],
            fixes_skipped: vec![],
            dry_run: true,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("dry-run"), "LLM output must mention dry-run");
        for &glyph in RETIRED_GLYPHS {
            assert!(
                !out.contains(glyph),
                "retired glyph `{glyph}` must not appear"
            );
        }
    }

    // --- No retired glyphs in human output ---

    #[test]
    fn no_fix_view_human_no_retired_glyph() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let reports = vec![stub_report("alpha", vec![v])];
        let view = ValidateNoFixView::from_reports(&reports);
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

    #[test]
    fn fix_view_human_no_retired_glyph() {
        let reports = vec![stub_report("alpha", vec![])];
        let summary = FixSummary {
            fixes_applied: vec![FixApplied {
                file: PathBuf::from("/tmp/INBOX.md"),
                code: ViolationCode::MissingPiFile,
                change: "created".to_owned(),
            }],
            fixes_skipped: vec![],
            dry_run: false,
        };
        let view = ValidateFixView::from_reports_and_summary(&reports, &summary);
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
