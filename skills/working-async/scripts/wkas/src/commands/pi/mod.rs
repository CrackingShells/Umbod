//! PI-facing handler stubs.
//!
//! Each function prints `not yet implemented: <subcommand>` and returns
//! [`Ok`] with exit code 0. Business logic lands in later leaf tasks.
//!
//! Stubs accept their argument signatures verbatim from [`crate::cli`] so the
//! eventual implementation drops in without changing call sites.

use crate::cli::{PriorityLevel, ReportType};
use anyhow::Result;

/// `wkas init <topic-slug>` stub.
pub fn init(_topic_slug: &str) -> Result<()> {
    println!("not yet implemented: init");
    Ok(())
}

/// `wkas pause <topic>` stub.
pub fn pause(_topic: &str) -> Result<()> {
    println!("not yet implemented: pause");
    Ok(())
}

/// `wkas resume <topic>` stub.
pub fn resume(_topic: &str) -> Result<()> {
    println!("not yet implemented: resume");
    Ok(())
}

/// `wkas reopen <topic> --confirm` stub.
pub fn reopen(_topic: &str, _confirm: bool) -> Result<()> {
    println!("not yet implemented: reopen");
    Ok(())
}

/// `wkas close <topic>` stub.
pub fn close(_topic: &str) -> Result<()> {
    println!("not yet implemented: close");
    Ok(())
}

/// `wkas priority <topic> <level>` stub.
pub fn priority(_topic: &str, _level: PriorityLevel) -> Result<()> {
    println!("not yet implemented: priority");
    Ok(())
}

/// `wkas status [--detailed]` stub.
pub fn status(_detailed: bool) -> Result<()> {
    println!("not yet implemented: status");
    Ok(())
}

/// `wkas show <topic>` stub.
pub fn show(_topic: &str) -> Result<()> {
    println!("not yet implemented: show");
    Ok(())
}

/// `wkas asks` stub.
pub fn asks() -> Result<()> {
    println!("not yet implemented: asks");
    Ok(())
}

/// `wkas next [--explain]` stub.
pub fn next(_explain: bool) -> Result<()> {
    println!("not yet implemented: next");
    Ok(())
}

/// `wkas validate [--fix --confirm]` stub.
pub fn validate(_fix: bool, _confirm: bool) -> Result<()> {
    println!("not yet implemented: validate");
    Ok(())
}

/// `wkas repair <topic>` stub.
pub fn repair(_topic: &str) -> Result<()> {
    println!("not yet implemented: repair");
    Ok(())
}

/// `wkas ack <topic>` stub.
pub fn ack(_topic: &str) -> Result<()> {
    println!("not yet implemented: ack");
    Ok(())
}

/// `wkas inbox <topic> --append "..." [--re-cycle N]` stub.
pub fn inbox(_topic: &str, _append: &str, _re_cycle: Option<u32>) -> Result<()> {
    println!("not yet implemented: inbox");
    Ok(())
}

/// `wkas search-reports <query> [--topic X] [--type T]` stub.
pub fn search_reports(
    _query: &str,
    _topic: Option<&str>,
    _report_type: Option<ReportType>,
) -> Result<()> {
    println!("not yet implemented: search-reports");
    Ok(())
}
