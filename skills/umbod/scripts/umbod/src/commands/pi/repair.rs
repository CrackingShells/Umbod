//! `umbod repair <topic> [--confirm]` — last-resort, single-topic
//! schema repair.
//!
//! Distinguished from `umbod validate --fix` by being scoped to one
//! topic with a more aggressive (but still schema-only) policy: in
//! addition to the four codes [`fix_violations`] handles project-wide,
//! `repair` will recreate a missing INTENT.md *as an empty
//! placeholder* — the PI must still author the brief afterward, but
//! the placeholder unblocks downstream commands like `umbod next` and
//! `umbod begin-cycle`. The
//! protocol's "PI authors the brief" rule is preserved by leaving the
//! placeholder body intentionally blank with a `# Brief\n\n<PI fills
//! this in>\n` skeleton — identical to what `umbod init` writes.
//!
//! Same `--confirm` discipline as `validate --fix`: dry-run unless
//! `--confirm` is passed.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::git_ops::assert_head_on_working_branch;
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;
use crate::validate::{validate_project, ValidationReport, ViolationCode};

// ---------------------------------------------------------------------------
// Internal plan type
// ---------------------------------------------------------------------------

/// Outcome of one repair plan entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RepairAction {
    file: PathBuf,
    code: ViolationCode,
    change: String,
}

// ---------------------------------------------------------------------------
// Typed view structs — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// One action row inside [`RepairView`].
///
/// Field names and ordering match the previous `render_plan_json` helper
/// exactly so the JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct RepairActionView {
    /// Violation code triggering the action.
    pub code: String,
    /// Absolute path of the file to be written (or already written).
    pub file: String,
    /// Short description of the change.
    pub change: String,
}

/// Top-level repair JSON envelope.
///
/// Matches the shape produced by the previous `render_plan_json` helper
/// byte-for-byte (key order fixed by struct field order + `serde_json`).
#[derive(Debug, Clone, Serialize)]
pub struct RepairView {
    /// Topic slug that was (or would be) repaired.
    pub topic: String,
    /// `true` iff `--confirm` was NOT passed.
    pub dry_run: bool,
    /// Repair actions planned or applied.
    pub actions: Vec<RepairActionView>,
}

impl RepairView {
    /// Build a [`RepairView`] from the topic report and plan.
    #[must_use]
    fn from_plan(report: &ValidationReport, plan: &[RepairAction], dry_run: bool) -> Self {
        let actions = plan
            .iter()
            .map(|a| RepairActionView {
                code: a.code.as_str().to_owned(),
                file: a.file.display().to_string(),
                change: a.change.clone(),
            })
            .collect();
        Self {
            topic: report.topic.clone(),
            dry_run,
            actions,
        }
    }

    /// Derive the presentation [`Document`] for human/LLM rendering.
    ///
    /// Dry-run shows the plan with `Severity::Warn` on each action;
    /// live mode shows applied actions with `Severity::Ok`.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(Some(format!("umbod repair {}", self.topic)));

        if self.dry_run {
            doc.push(Block::Callout {
                severity: Severity::Warn,
                text: format!(
                    "dry-run repair for `{}` ({} action(s)). Pass --confirm to apply.",
                    self.topic,
                    self.actions.len(),
                ),
            });
        } else {
            doc.push(Block::Callout {
                severity: Severity::Ok,
                text: format!(
                    "repaired `{}` ({} action(s)).",
                    self.topic,
                    self.actions.len(),
                ),
            });
        }

        if self.actions.is_empty() {
            doc.push(Block::Empty("nothing to repair".to_owned()));
            return doc;
        }

        let verb = if self.dry_run { "would" } else { "fixed" };
        let action_severity = if self.dry_run {
            Severity::Warn
        } else {
            Severity::Ok
        };
        let action_blocks: Vec<Block> = self
            .actions
            .iter()
            .map(|a| {
                Block::KeyValues(vec![
                    (
                        verb.to_owned(),
                        Field::Severity {
                            text: a.code.clone(),
                            severity: action_severity,
                        },
                    ),
                    ("file".to_owned(), Field::Path(PathBuf::from(&a.file))),
                    ("change".to_owned(), Field::Plain(a.change.clone())),
                ])
            })
            .collect();

        doc.push(Block::Section {
            title: "Actions".to_owned(),
            blocks: action_blocks,
            accent: None,
        });

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Full-featured implementation accepting an explicit [`OutputMode`] and
/// [`ColorConfig`]. Used by the CLI dispatcher and future tests for LLM output.
///
/// # Errors
///
/// See [`run_repair`].
pub fn run_repair_to_with_mode<W: std::io::Write>(
    project_root: &Path,
    topic: &str,
    confirm: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    // Branch-alignment gate: PI mutations land on `main`. Run before
    // validation so a misplaced invocation never appears to be a
    // "nothing to repair" no-op.
    let repo = Repository::open(project_root)
        .with_context(|| format!("failed to open git repo at `{}`", project_root.display()))?;
    assert_head_on_working_branch(&repo)?;
    let reports = validate_project(project_root)
        .with_context(|| format!("validation failed at `{}`", project_root.display()))?;
    let report = reports
        .iter()
        .find(|r| r.topic == topic)
        .ok_or_else(|| anyhow!("topic `{topic}` not found under __threads__/"))?;

    let plan = plan_repair(report);
    let dry_run = !confirm;

    if dry_run {
        let view = RepairView::from_plan(report, &plan, true);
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
        return Ok(());
    }

    // Live apply.
    let mut applied: Vec<RepairAction> = Vec::with_capacity(plan.len());
    for a in &plan {
        apply_repair(a)?;
        applied.push(a.clone());
    }
    let view = RepairView::from_plan(report, &applied, false);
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
    Ok(())
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// Build the repair plan for `report`. `repair` extends the
/// `validate --fix` allow-list with an INTENT.md placeholder action.
fn plan_repair(report: &ValidationReport) -> Vec<RepairAction> {
    let mut plan: Vec<RepairAction> = Vec::new();
    for v in &report.violations {
        match v.code {
            ViolationCode::MissingPiFile => {
                let label = v
                    .file
                    .file_name()
                    // BORROW: file_name returns Option<&OsStr>; only used
                    // to drive the canonical-header lookup.
                    .and_then(|os| os.to_str())
                    .unwrap_or("");
                if let Some(header) = canonical_header(label) {
                    plan.push(RepairAction {
                        file: v.file.clone(),
                        code: v.code,
                        change: format!(
                            "create {label} with canonical header `{}`",
                            header.trim_end()
                        ),
                    });
                }
            }
            ViolationCode::IntentMissing => {
                plan.push(RepairAction {
                    file: v.file.clone(),
                    code: v.code,
                    change: "create INTENT.md placeholder (PI must still author the brief)"
                        .to_owned(),
                });
            }
            ViolationCode::StatusFrontmatterSchema => {
                // Defer to `validate --fix` semantics here; we record
                // the action but signal the change line accordingly.
                plan.push(RepairAction {
                    file: v.file.clone(),
                    code: v.code,
                    change: "re-emit STATUS frontmatter with safe defaults for missing optional fields"
                        .to_owned(),
                });
            }
            // Codes the protocol never auto-repairs even from `repair`.
            // EXPLICIT: each branch is a deliberate "skip" so the match
            // remains exhaustive and any future ViolationCode addition
            // forces an audit at this site.
            ViolationCode::QuestionsMalformed
            | ViolationCode::OrphanCycleDir
            | ViolationCode::CycleDirHashDrift
            | ViolationCode::TaggedCycleStaged
            | ViolationCode::IntentWriteOnTopic
            | ViolationCode::QuestionStrikeDrift => {}
        }
    }
    plan
}

fn canonical_header(file_name: &str) -> Option<&'static str> {
    match file_name {
        "INBOX.md" => Some("# Inbox\n"),
        "QUESTIONS.md" => Some("# Questions\n"),
        _ => None,
    }
}

/// Apply one [`RepairAction`].
fn apply_repair(action: &RepairAction) -> Result<()> {
    if let Some(parent) = action.file.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to mkdir `{}`", parent.display()))?;
    }
    match action.code {
        ViolationCode::MissingPiFile => {
            let label = action
                .file
                .file_name()
                .and_then(|os| os.to_str())
                .unwrap_or("");
            let Some(header) = canonical_header(label) else {
                return Err(anyhow!(
                    "internal: not auto-creatable: {label}",
                ));
            };
            fs::write(&action.file, header)
                .with_context(|| format!("failed to write `{}`", action.file.display()))?;
        }
        ViolationCode::IntentMissing => {
            // BORROW: format builds an owned String; write borrows it.
            let placeholder = "# Brief\n\n<PI fills this in>\n";
            fs::write(&action.file, placeholder)
                .with_context(|| format!("failed to write `{}`", action.file.display()))?;
        }
        ViolationCode::StatusFrontmatterSchema => {
            // Delegate to the same routine `validate --fix` uses by
            // running fix_violations on a synthetic single-violation
            // report. We construct it inline rather than expose a
            // `fix_status_only` API to keep the validate module's
            // public surface stable.
            let dummy_report = crate::validate::ValidationReport {
                topic: String::new(),
                violations: vec![crate::validate::Violation {
                    file: action.file.clone(),
                    line: None,
                    code: action.code,
                    message: action.change.clone(),
                }],
                checks_run: 1,
            };
            let _ = crate::validate::fix_violations(&[dummy_report], true)
                .with_context(|| format!("failed to repair `{}`", action.file.display()))?;
        }
        // EXPLICIT: only the four codes above are repairable; the
        // planner already filtered the rest. Reaching this branch is
        // a logic bug.
        ViolationCode::QuestionsMalformed
        | ViolationCode::OrphanCycleDir
        | ViolationCode::CycleDirHashDrift
        | ViolationCode::TaggedCycleStaged
        | ViolationCode::IntentWriteOnTopic
        | ViolationCode::QuestionStrikeDrift => {
            return Err(anyhow!(
                "internal: code `{}` reached apply_repair; planner should have filtered it",
                action.code.as_str(),
            ));
        }
    }
    Ok(())
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::render::doc::RETIRED_GLYPHS;
    use crate::validate::{ValidationReport, Violation};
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
            message: format!("synthetic: {}", code.as_str()),
        }
    }

    // --- RepairView ---

    #[test]
    fn repair_view_dry_run_true_when_confirm_false() {
        let report = stub_report("alpha", vec![]);
        let plan: Vec<RepairAction> = vec![];
        let view = RepairView::from_plan(&report, &plan, true);
        assert!(view.dry_run);
        assert_eq!(view.topic, "alpha");
        assert!(view.actions.is_empty());
    }

    #[test]
    fn repair_view_action_fields_preserved() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let report = stub_report("alpha", vec![v.clone()]);
        let plan = vec![RepairAction {
            file: v.file.clone(),
            code: v.code,
            change: "create INBOX.md".to_owned(),
        }];
        let view = RepairView::from_plan(&report, &plan, false);
        assert_eq!(view.actions.len(), 1);
        assert_eq!(view.actions[0].code, "missing-pi-file");
        assert!(view.actions[0].file.ends_with("INBOX.md"));
    }

    #[test]
    fn repair_view_json_has_required_keys() {
        let report = stub_report("alpha", vec![]);
        let plan: Vec<RepairAction> = vec![];
        let view = RepairView::from_plan(&report, &plan, true);
        let json = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["topic"], "alpha");
        assert_eq!(parsed["dry_run"], true);
        assert!(parsed["actions"].is_array());
    }

    #[test]
    fn repair_view_to_document_dry_run_has_warn_callout() {
        let report = stub_report("alpha", vec![]);
        let plan: Vec<RepairAction> = vec![];
        let view = RepairView::from_plan(&report, &plan, true);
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
    fn repair_view_to_document_live_has_ok_callout() {
        let report = stub_report("alpha", vec![]);
        let plan: Vec<RepairAction> = vec![];
        let view = RepairView::from_plan(&report, &plan, false);
        let doc = view.to_document();
        let has_ok = doc.blocks.iter().any(|b| {
            matches!(
                b,
                Block::Callout {
                    severity: Severity::Ok,
                    ..
                }
            )
        });
        assert!(has_ok, "live repair must emit an Ok callout");
    }

    #[test]
    fn repair_view_llm_output_is_uncoloured() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let report = stub_report("alpha", vec![v.clone()]);
        let plan = vec![RepairAction {
            file: v.file,
            code: v.code,
            change: "create INBOX.md".to_owned(),
        }];
        let view = RepairView::from_plan(&report, &plan, true);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must have no ANSI escapes; got: {out:?}"
        );
    }

    #[test]
    fn repair_view_llm_output_mentions_topic_and_code() {
        let v = stub_violation(ViolationCode::MissingPiFile, "/tmp/INBOX.md");
        let report = stub_report("alpha", vec![v.clone()]);
        let plan = vec![RepairAction {
            file: v.file,
            code: v.code,
            change: "create INBOX.md".to_owned(),
        }];
        let view = RepairView::from_plan(&report, &plan, false);
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(out.contains("alpha"), "LLM output must contain topic");
        assert!(
            out.contains("missing-pi-file"),
            "LLM output must contain violation code"
        );
    }

    #[test]
    fn repair_view_human_no_retired_glyph() {
        let v = stub_violation(ViolationCode::IntentMissing, "/tmp/INTENT.md");
        let report = stub_report("alpha", vec![v.clone()]);
        let plan = vec![RepairAction {
            file: v.file,
            code: v.code,
            change: "create placeholder".to_owned(),
        }];
        let view = RepairView::from_plan(&report, &plan, true);
        let doc = view.to_document();
        let color = ColorConfig::disabled();
        let out = HumanRenderer::new(&color).render(&doc);
        for &glyph in RETIRED_GLYPHS {
            assert!(
                !out.contains(glyph),
                "retired glyph `{glyph}` must not appear in human output"
            );
        }
    }
}
