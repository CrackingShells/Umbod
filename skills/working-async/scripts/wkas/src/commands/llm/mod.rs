//! LLM-facing handler stubs.
//!
//! Each function prints `not yet implemented: <subcommand>` and returns
//! [`Ok`] with exit code 0. Business logic lands in later leaf tasks.

use crate::cli::CycleOutcome;
use anyhow::Result;
use std::path::Path;

/// `wkas wake [--dry-run]` stub.
pub fn wake(_dry_run: bool) -> Result<()> {
    println!("not yet implemented: wake");
    Ok(())
}

/// `wkas diff <topic> [--from N] [--to N]` stub.
pub fn diff(_topic: &str, _from: Option<u32>, _to: Option<u32>) -> Result<()> {
    println!("not yet implemented: diff");
    Ok(())
}

/// `wkas begin-cycle <topic> [--resume] [--abort-prior]` stub.
pub fn begin_cycle(_topic: &str, _resume: bool, _abort_prior: bool) -> Result<()> {
    println!("not yet implemented: begin-cycle");
    Ok(())
}

/// `wkas finish-cycle <topic> --outcome ... --next-decision ... ...` stub.
///
/// Argument list mirrors the design plan's `wkas finish-cycle` invocation:
/// outcome, next-decision pointer, artifacts, roadmap refs, worklog file,
/// optional escalation reason, and the `--no-tag` crash-recovery escape.
#[allow(clippy::too_many_arguments)] // CLI surface mirrors design-plan signature 1:1.
pub fn finish_cycle(
    _topic: &str,
    _outcome: CycleOutcome,
    _next_decision: &str,
    _artifacts: &[String],
    _roadmap_refs: &[String],
    _worklog_file: &Path,
    _escalation_reason: Option<&str>,
    _no_tag: bool,
) -> Result<()> {
    println!("not yet implemented: finish-cycle");
    Ok(())
}

/// `wkas abort-cycle <topic>` stub.
pub fn abort_cycle(_topic: &str) -> Result<()> {
    println!("not yet implemented: abort-cycle");
    Ok(())
}

/// `wkas ask <topic> "<question>"` stub.
pub fn ask(_topic: &str, _question: &str) -> Result<()> {
    println!("not yet implemented: ask");
    Ok(())
}

/// `wkas inbox-ack <topic> --items i1,i2,...` stub.
pub fn inbox_ack(_topic: &str, _items: &[String]) -> Result<()> {
    println!("not yet implemented: inbox-ack");
    Ok(())
}
