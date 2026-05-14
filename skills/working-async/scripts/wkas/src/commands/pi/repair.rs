//! `wkas repair <topic> [--confirm]` — last-resort, single-topic
//! schema repair.
//!
//! Distinguished from `wkas validate --fix` by being scoped to one
//! topic with a more aggressive (but still schema-only) policy: in
//! addition to the four codes [`fix_violations`] handles project-wide,
//! `repair` will recreate a missing INTENT.md *as an empty
//! placeholder* — the PI must still author the brief afterward, but
//! the placeholder unblocks downstream commands like `wkas wake`. The
//! protocol's "PI authors the brief" rule is preserved by leaving the
//! placeholder body intentionally blank with a `# Brief\n\n<PI fills
//! this in>\n` skeleton — identical to what `wkas init` writes.
//!
//! Same `--confirm` discipline as `validate --fix`: dry-run unless
//! `--confirm` is passed.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde_json::json;

use crate::git_ops::assert_head_on_main;
use crate::validate::{validate_project, ValidationReport, ViolationCode};

/// Outcome of one repair plan entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RepairAction {
    file: PathBuf,
    code: ViolationCode,
    change: String,
}

/// Run `wkas repair <topic> [--confirm]` against `project_root`.
///
/// # Errors
///
/// - [`anyhow::Error`] when the topic is not found in the validation
///   report, when validation itself fails, or when a write fails in
///   `--confirm` mode.
pub fn run_repair(
    project_root: &Path,
    topic: &str,
    confirm: bool,
    json_mode: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_repair_to(project_root, topic, confirm, json_mode, &mut stdout)
}

/// Same as [`run_repair`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_repair`]. Additionally returns I/O errors from `out`.
pub fn run_repair_to<W: std::io::Write>(
    project_root: &Path,
    topic: &str,
    confirm: bool,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    // Branch-alignment gate: PI mutations land on `main`. Run before
    // validation so a misplaced invocation never appears to be a
    // "nothing to repair" no-op.
    let repo = Repository::open(project_root)
        .with_context(|| format!("failed to open git repo at `{}`", project_root.display()))?;
    assert_head_on_main(&repo)?;
    let reports = validate_project(project_root)
        .with_context(|| format!("validation failed at `{}`", project_root.display()))?;
    let report = reports
        .iter()
        .find(|r| r.topic == topic)
        .ok_or_else(|| anyhow!("topic `{topic}` not found under __threads__/"))?;

    let plan = plan_repair(report);
    let dry_run = !confirm;

    if dry_run {
        if json_mode {
            writeln!(out, "{}", render_plan_json(report, &plan, true))?;
        } else {
            writeln!(
                out,
                "dry-run repair for `{topic}` ({n} action(s)). Pass --confirm to apply.",
                n = plan.len(),
            )?;
            for a in &plan {
                writeln!(
                    out,
                    "  would {code}  {file}  {change}",
                    code = a.code.as_str(),
                    file = a.file.display(),
                    change = a.change,
                )?;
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
    if json_mode {
        writeln!(out, "{}", render_plan_json(report, &applied, false))?;
    } else {
        writeln!(
            out,
            "repaired `{topic}` ({n} action(s)).",
            n = applied.len()
        )?;
        for a in &applied {
            writeln!(
                out,
                "  fixed {code}  {file}  {change}",
                code = a.code.as_str(),
                file = a.file.display(),
                change = a.change,
            )?;
        }
    }
    Ok(())
}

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
            | ViolationCode::IntentWriteOnTopic => {}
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
        | ViolationCode::IntentWriteOnTopic => {
            return Err(anyhow!(
                "internal: code `{}` reached apply_repair; planner should have filtered it",
                action.code.as_str(),
            ));
        }
    }
    Ok(())
}

fn render_plan_json(
    report: &ValidationReport,
    plan: &[RepairAction],
    dry_run: bool,
) -> String {
    let actions: Vec<serde_json::Value> = plan
        .iter()
        .map(|a| {
            json!({
                "code": a.code.as_str(),
                "file": a.file.display().to_string(),
                "change": a.change,
            })
        })
        .collect();
    let payload = json!({
        "topic": report.topic,
        "dry_run": dry_run,
        "actions": actions,
    });
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
}
