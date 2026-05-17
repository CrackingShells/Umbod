//! `wkas validate [--fix --confirm]` — wire the validation aggregator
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

use std::path::Path;
use std::process;

use anyhow::{anyhow, Context as _, Result};
use serde_json::json;

use crate::validate::{
    fix_violations, report_human, validate_project, FixSummary, ValidationReport,
};

/// Run `wkas validate`, writing to stdout.
///
/// In no-fix mode with one or more violations the process exits with
/// code 1 directly via [`process::exit`] *after* the report has been
/// printed — this matches the leaf spec ("Exit code: 0 = no
/// violations, 1 = violations remain after no-fix run") without
/// surfacing an empty `anyhow` error chain to the PI.
///
/// # Errors
///
/// - [`anyhow::Error`] when [`validate_project`] cannot enumerate
///   topics (e.g. `__threads__/` missing) or when stdout raises an
///   I/O error during the write.
pub fn run_validate(
    project_root: &Path,
    fix: bool,
    confirm: bool,
    json_mode: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    let exit_code = run_validate_to(project_root, fix, confirm, json_mode, &mut stdout)?;
    if exit_code != 0 {
        // Flush before exit so the report reaches the PI on
        // line-buffered terminals.
        use std::io::Write as _;
        let _ = stdout.flush();
        process::exit(exit_code);
    }
    Ok(())
}

/// Same as [`run_validate`] but writes into the supplied writer and
/// **returns the would-be exit code** rather than calling
/// [`process::exit`]. Tests use this entry point so they can assert
/// the no-fix-with-violations case ends in `1` without ending the
/// test runner process.
///
/// # Errors
///
/// See [`run_validate`]. Additionally returns I/O errors from `out`.
pub fn run_validate_to<W: std::io::Write>(
    project_root: &Path,
    fix: bool,
    confirm: bool,
    json_mode: bool,
    out: &mut W,
) -> Result<i32> {
    let reports = validate_project(project_root)
        .with_context(|| format!("validation failed at `{}`", project_root.display()))?;

    if !fix {
        // Pure report; no fix path.
        if json_mode {
            writeln!(out, "{}", render_no_fix_json(&reports))?;
        } else {
            write!(out, "{}", report_human(&reports))?;
        }
        let any_violations = reports.iter().any(|r| !r.is_clean());
        return Ok(if any_violations { 1 } else { 0 });
    }

    // Fix path: dry-run unless `--confirm`.
    let summary = fix_violations(&reports, confirm)
        .map_err(|e| anyhow!("fix planning failed: {e}"))?;

    if json_mode {
        writeln!(out, "{}", render_fix_summary_json(&reports, &summary))?;
    } else {
        // Human-readable composition: dry-run banner / summary line +
        // the existing `FixSummary::render`. The dry-run case prints
        // the diff plan that the leaf spec calls for; live mode prints
        // a "fixed" line per applied repair.
        write!(out, "{}", report_human(&reports))?;
        write!(out, "{}", summary.render())?;
    }
    Ok(0)
}

/// Render the no-fix `wkas validate --json` envelope per the
/// `cmd_ux_polish` leaf spec.
///
/// The envelope keeps the per-topic reports under a `reports` field
/// (back-compatible with existing consumers) while surfacing a flat
/// `violations` aggregate and a `checks_run` total at the top level —
/// the schema the leaf's UX requirements call out explicitly.
fn render_no_fix_json(reports: &[ValidationReport]) -> String {
    let report_payload: Vec<serde_json::Value> = reports
        .iter()
        .map(|r| {
            let viols: Vec<serde_json::Value> = r
                .violations
                .iter()
                .map(|v| {
                    json!({
                        "topic": r.topic,
                        "code": v.code.as_str(),
                        "file": v.file.display().to_string(),
                        "line": v.line,
                        "message": v.message,
                    })
                })
                .collect();
            json!({
                "topic": r.topic,
                "checks_run": r.checks_run,
                "violations": viols,
            })
        })
        .collect();

    // CAST: `checks_run` is `usize`; we promote to `u64` for JSON to
    // dodge the "not all archs are 64-bit" trap. No truncation since
    // `usize::MAX <= u64::MAX` on every supported target.
    let checks_run: u64 = reports.iter().map(|r| r.checks_run as u64).sum();
    let violations_flat: Vec<serde_json::Value> = reports
        .iter()
        .flat_map(|r| {
            r.violations.iter().map(move |v| {
                json!({
                    "topic": r.topic,
                    "code": v.code.as_str(),
                    "file": v.file.display().to_string(),
                    "line": v.line,
                    "message": v.message,
                })
            })
        })
        .collect();
    let payload = json!({
        "reports": report_payload,
        "violations": violations_flat,
        "checks_run": checks_run,
    });
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
}

/// Render the fix summary as JSON, including the underlying validation
/// reports so machine consumers can reconstruct the full picture.
fn render_fix_summary_json(reports: &[ValidationReport], summary: &FixSummary) -> String {
    let report_payload: Vec<serde_json::Value> = reports
        .iter()
        .map(|r| {
            let viols: Vec<serde_json::Value> = r
                .violations
                .iter()
                .map(|v| {
                    json!({
                        "code": v.code.as_str(),
                        "file": v.file.display().to_string(),
                        "line": v.line,
                        "message": v.message,
                    })
                })
                .collect();
            json!({
                "topic": r.topic,
                "checks_run": r.checks_run,
                "violations": viols,
            })
        })
        .collect();
    let applied: Vec<serde_json::Value> = summary
        .fixes_applied
        .iter()
        .map(|f| {
            json!({
                "code": f.code.as_str(),
                "file": f.file.display().to_string(),
                "change": f.change,
            })
        })
        .collect();
    let skipped: Vec<serde_json::Value> = summary
        .fixes_skipped
        .iter()
        .map(|s| {
            json!({
                "code": s.code.as_str(),
                "file": s.file.display().to_string(),
                "reason": s.reason,
            })
        })
        .collect();
    let payload = json!({
        "reports": report_payload,
        "fixes_applied": applied,
        "fixes_skipped": skipped,
        "dry_run": summary.dry_run,
    });
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
}
