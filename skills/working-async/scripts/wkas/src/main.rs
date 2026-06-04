//! `wkas` — working-async CLI entry point.
//!
//! Parses argv via [`cli::Cli`] and dispatches to a per-subcommand
//! handler. The dispatcher itself is split out from `main` so tests can
//! call it without spawning a child process; `main` adds the top-level
//! error formatting (`wkas: error[<code>]: <message>`) and exit-code
//! mapping defined by the [`ux::error::WkasError`] taxonomy.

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
// `gitignore` helper module for managing the wkas-managed `.wkas/`
// rule. Consumed by `commands::pi::init`; also exposed via `lib.rs`
// so tests can drive it directly. `dead_code` suppression mirrors the
// other shared modules pending broader call-site adoption.
#[allow(dead_code)]
mod gitignore;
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
// glyph constants. The colour subsystem is wired into the read
// commands directly; the error taxonomy is consumed by the top-level
// formatter below. Suppress dead-code so the JSON envelope helpers stay
// available to handlers without warning when a particular code path
// has not yet adopted them.
#[allow(dead_code)]
mod ux;
// Cross-skill integration adapters (e.g. `dirtree-rdm.sh` shell-out for
// roadmap node updates). The binary uses these via the command handlers;
// `dead_code` is suppressed for symmetry with the other shared modules.
#[allow(dead_code)]
mod integration;
// Conventional Commits message formatting. Every commit produced by
// `wkas` flows through `commits::format_message`. Suppress dead_code
// because the helper is consumed via the per-handler call sites; the
// binary's dispatch table only references it transitively.
#[allow(dead_code)]
mod commits;

use std::io::Write as _;
use std::process::ExitCode;

use anyhow::Result;
use clap::Parser;

use crate::cli::{Cli, Command};
use crate::ux::error::WkasError;
use crate::ux::json::ErrEnvelope;

fn main() -> ExitCode {
    let args = Cli::parse();
    let json = args.json;
    match dispatch(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => format_error(&err, json),
    }
}

/// Format `err` to stderr per the leaf spec and return the
/// corresponding [`ExitCode`].
///
/// Resolution order:
/// 1. If the error chain contains a [`WkasError`], use its `code()` and
///    `exit_code()`.
/// 2. Otherwise fall back to `E_INTERNAL` (exit code 15).
///
/// Human format: `wkas: error[<code>]: <message>`. JSON format:
/// `{"ok":false,"code":"<code>","error":"<message>"}` on a single line.
///
/// Always succeeds — even if stderr is closed the [`ExitCode`] still
/// propagates the failure.
fn format_error(err: &anyhow::Error, json: bool) -> ExitCode {
    let (code, exit_code) = err
        .chain()
        .find_map(|e| e.downcast_ref::<WkasError>())
        .map_or(("E_INTERNAL", 15_i32), |w| (w.code(), w.exit_code()));

    let message = format!("{err:#}");
    let stderr = std::io::stderr();
    let mut handle = stderr.lock();
    if json {
        let env = ErrEnvelope::new(code, message);
        let _ = writeln!(handle, "{}", env.to_line());
    } else {
        let _ = writeln!(handle, "wkas: error[{code}]: {message}");
    }
    let _ = handle.flush();

    // CAST: `exit_code` is i32 (a sentinel taxonomy < 16); ExitCode
    // takes u8. Both representations are well within u8 range; the
    // wrapping behaviour does not affect the values we ever emit.
    ExitCode::from(exit_code as u8)
}

/// Dispatch a parsed [`Cli`] to its handler.
///
/// Split out from [`main`] so tests can call it directly without
/// spawning a child process.
///
/// # Errors
///
/// Returns the handler's error verbatim. The top-level [`main`]
/// formats it via [`format_error`] before exiting; tests can inspect
/// the error chain directly.
fn dispatch(args: Cli) -> Result<()> {
    // Global flags surfaced to every handler that needs them. Mutating
    // commands now also honour `--json` (the cmd_ux_polish leaf
    // promoted their success summary to a JSON envelope under
    // `--json`); `--no-color` is read-side only.
    let json = args.json;
    let no_color = args.no_color;

    match args.command {
        // PI lifecycle
        Command::Init { topic_slug } => commands::pi::init(&topic_slug, json),
        Command::Pause { topic } => commands::pi::pause(&topic, json),
        Command::Resume { topic } => commands::pi::resume(&topic, json),
        Command::Reopen { topic, confirm } => commands::pi::reopen(&topic, confirm, json),
        Command::Close { topic } => commands::pi::close(&topic, json),
        Command::Priority { topic, level } => commands::pi::priority(&topic, level, json),

        // PI read
        Command::Status { detailed } => commands::pi::status(detailed, json, no_color),
        Command::Show { topic } => commands::pi::show(&topic, json),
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
        Command::Ack { topic } => commands::pi::ack(&topic, json),
        Command::Inbox {
            topic,
            append,
            re_cycle,
        } => commands::pi::inbox(&topic, &append, re_cycle, json),
        Command::Questions {
            all,
            topic,
            open,
            answered,
            id,
            answer,
            overwrite,
            append,
        } => commands::shared::questions(
            all,
            topic.as_deref(),
            open,
            answered,
            id.as_deref(),
            answer.as_deref(),
            overwrite,
            append,
            json,
            no_color,
        ),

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
            worklog,
            escalation_reason,
            no_tag,
        } => commands::llm::finish_cycle(
            &topic,
            outcome,
            &next_decision,
            &artifacts,
            &roadmap_refs,
            &worklog,
            escalation_reason.as_deref(),
            no_tag,
            json,
        ),
        Command::AbortCycle { topic } => commands::llm::abort_cycle(&topic, json),

        // LLM signaling
        Command::Ask {
            topic,
            question,
            hard,
        } => commands::llm::ask(&topic, &question, hard, json),
        Command::InboxAck { topic, items } => commands::llm::inbox_ack(&topic, &items, json),
    }
}
