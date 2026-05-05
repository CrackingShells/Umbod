//! `wkas` — working-async CLI entry point.
//!
//! Parses argv via [`cli::Cli`] and dispatches to a per-subcommand handler
//! stub. At scaffold time every handler prints `not yet implemented: <name>`
//! and returns [`Ok`]; later leaves replace the stubs with real logic.

mod cli;
mod commands;
// Symbols defined in `cycles` are exposed via `lib.rs` and consumed by
// integration tests under `tests/`; the binary's command handlers do
// not yet wire them in (LLM cycle handlers are still scaffold stubs).
// Suppress dead_code here so `--release` stays warning-free until later
// leaves dispatch begin-cycle / finish-cycle / abort-cycle through this
// module.
#[allow(dead_code)]
mod cycles;
// `git_ops` is exposed via `lib.rs` and consumed by integration tests;
// the binary's command handlers do not yet call it directly. Suppress
// dead_code so `--release` stays warning-free until later leaves wire
// the worktree / snapshot / hook ops into the dispatch table.
#[allow(dead_code)]
mod git_ops;
// Symbols defined in `state` are exposed via `lib.rs` and consumed by
// integration tests under `tests/`; the binary itself does not yet
// reference them (handlers are still scaffold stubs). Suppress dead_code
// here so `--release` stays warning-free until later leaves wire the
// FSM into the command handlers.
#[allow(dead_code)]
mod state;
// `topics` and `questions` are exercised via `lib.rs` and integration
// tests; the binary's command handlers do not yet call them. Suppress
// dead_code until the wake / ask / status handlers wire them in.
#[allow(dead_code)]
mod topics;
#[allow(dead_code)]
mod questions;
#[allow(dead_code)]
mod validate;
// Cross-cutting UX helpers: colour, JSON envelopes, error taxonomy,
// glyph constants. Wired into the read commands directly and into the
// dispatch error formatter at the bottom of `main`. Step 1 lands the
// colour subsystem; step 2 wires JSON across read commands; step 3
// wires the error taxonomy through `main`. Suppress dead-code warnings
// until each step's wiring lands.
#[allow(dead_code)]
mod ux;

use anyhow::Result;
use clap::Parser;

use crate::cli::{Cli, Command};

fn main() -> Result<()> {
    let args = Cli::parse();
    dispatch(args)
}

/// Dispatch a parsed [`Cli`] to its handler stub.
///
/// Split out from `main` so tests can call it directly without spawning a
/// child process.
///
/// # Errors
///
/// Returns the handler's error verbatim. At scaffold time every handler
/// returns [`Ok`]; once business logic lands, errors will surface
/// FSM-violation / IO / validation failures.
fn dispatch(args: Cli) -> Result<()> {
    // Global flags are surfaced to the read-side handlers that need
    // them; mutating commands ignore both flags by design (they print
    // a single canonical "ok" line that needs no styling).
    let json = args.json;
    let no_color = args.no_color;

    match args.command {
        // PI lifecycle
        Command::Init { topic_slug } => commands::pi::init(&topic_slug),
        Command::Pause { topic } => commands::pi::pause(&topic),
        Command::Resume { topic } => commands::pi::resume(&topic),
        Command::Reopen { topic, confirm } => commands::pi::reopen(&topic, confirm),
        Command::Close { topic } => commands::pi::close(&topic),
        Command::Priority { topic, level } => commands::pi::priority(&topic, level),

        // PI read
        Command::Status { detailed } => commands::pi::status(detailed, json, no_color),
        Command::Show { topic } => commands::pi::show(&topic, json),
        Command::Asks => commands::pi::asks(json, no_color),
        Command::Next { explain } => commands::pi::next(explain, json, no_color),
        Command::Validate { fix, confirm } => commands::pi::validate(fix, confirm, json),
        Command::Repair { topic, confirm } => commands::pi::repair(&topic, confirm, json),
        Command::Log { topic, cycle } => commands::shared::log(&topic, cycle, json),
        Command::SearchReports {
            query,
            topic,
            report_type,
        } => commands::pi::search_reports(&query, topic.as_deref(), report_type, json),

        // PI signaling
        Command::Ack { topic } => commands::pi::ack(&topic),
        Command::Inbox {
            topic,
            append,
            re_cycle,
        } => commands::pi::inbox(&topic, &append, re_cycle),
        Command::Questions {
            all,
            topic,
            open,
            answered,
        } => commands::shared::questions(all, topic.as_deref(), open, answered, json, no_color),

        // LLM cycle
        Command::Wake { dry_run } => commands::llm::wake(dry_run, json),
        Command::Diff { topic, from, to } => commands::llm::diff(&topic, from, to, json),
        Command::BeginCycle {
            topic,
            resume,
            abort_prior,
        } => commands::llm::begin_cycle(&topic, resume, abort_prior, json),
        Command::FinishCycle {
            topic,
            outcome,
            next_decision,
            artifacts,
            roadmap_refs,
            worklog_file,
            escalation_reason,
            no_tag,
        } => commands::llm::finish_cycle(
            &topic,
            outcome,
            &next_decision,
            &artifacts,
            &roadmap_refs,
            &worklog_file,
            escalation_reason.as_deref(),
            no_tag,
            json,
        ),
        Command::AbortCycle { topic } => commands::llm::abort_cycle(&topic, json),

        // LLM signaling
        Command::Ask { topic, question } => commands::llm::ask(&topic, &question, json),
        Command::InboxAck { topic, items } => commands::llm::inbox_ack(&topic, &items, json),
    }
}
