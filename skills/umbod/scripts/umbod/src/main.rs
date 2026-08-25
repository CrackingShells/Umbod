//! `umbod` — umbod CLI entry point.
//!
//! Parses argv via [`cli::Cli`] and dispatches to a per-subcommand
//! handler. The dispatcher itself is split out from `main` so tests can
//! call it without spawning a child process; `main` adds the top-level
//! error formatting (canon Ch.4: red gutter `▏` + `error[<code>]` in
//! `c.halted` + message) and exit-code mapping defined by the
//! [`ux::error::UmbodError`] taxonomy.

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
// `gitignore` helper module for managing the umbod-managed `.umbod/`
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
// Shared atomic-write primitive extracted from `state::write_status`'s
// temp-file + rename recipe. Consumed by `config` (this leaf);
// `dead_code` suppression mirrors the other shared modules pending
// broader call-site adoption.
#[allow(dead_code)]
mod fs_util;
// Cross-project registry (`~/.config/umbod/projects.toml`). Exposed
// via `lib.rs` and exercised by its own unit tests; the binary's
// dispatch table does not yet route a `umbod project` subcommand to
// it. `dead_code` suppression mirrors the other shared modules
// pending that wiring (out of scope for this leaf).
#[allow(dead_code)]
mod config;
// `topics` and `questions` are exercised via `lib.rs` and integration
// tests, and directly by several command handlers (`ask`, `status`,
// `next`, `inbox-ack`, and others). `dead_code` suppression is kept
// for symmetry with the other shared modules below.
#[allow(dead_code)]
mod topics;
// One implementation per topic/id resolution axis (`resolve_topic_pattern`,
// `topic_pattern_matches`, `id_pattern_matches`), exposed via `lib.rs`.
// Consumed on the binary side by `commands::shared::questions` (`-t/-i`
// read filters), `commands::pi::answer` and `commands::llm::ask` (both
// via `resolve_topic_pattern`).
mod matcher;
// Shared read-only topic-selection predicate consumed by
// `topics::select_next_topic` and `commands::pi::next`. Exposed via
// `lib.rs` so integration tests can drive it directly; `dead_code` is
// suppressed for symmetry with the other shared modules pending
// broader call-site adoption.
#[allow(dead_code)]
mod selection;
#[allow(dead_code)]
mod questions;
#[allow(dead_code)]
mod validate;
// Cross-cutting UX helpers: colour, JSON envelopes, error taxonomy,
// and the render-from-model layer. The colour subsystem and error
// taxonomy are consumed directly by the dispatch / format-error paths;
// `JsonRenderer`, `ColorConfig::enabled`, `detect_for_writer`, the
// `UmbodError` variants (`ConcurrentEdit`, `ValidationFailed`,
// `Internal`), `Block::List { ordered }`, and `DiffLine::Context` are
// exposed via `lib.rs` and consumed by integration tests — the binary's
// dispatch table does not yet reach them. Suppress dead-code here to
// keep `--release` warning-free until those call-sites are wired in.
#[allow(dead_code)]
mod ux;
// Cross-skill integration adapters (e.g. `dirtree-rdm.sh` shell-out for
// roadmap node updates). The binary uses these via the command handlers;
// `dead_code` is suppressed for symmetry with the other shared modules.
#[allow(dead_code)]
mod integration;
// Conventional Commits message formatting. Every commit produced by
// `umbod` flows through `commits::format_message`. Suppress dead_code
// because the helper is consumed via the per-handler call sites; the
// binary's dispatch table only references it transitively.
#[allow(dead_code)]
mod commits;
// Commit-author identity resolution. Exposed via `lib.rs` and consumed
// by the command handlers; `dead_code` is suppressed until the wiring
// leaves replace the hardcoded signatures at every commit site.
#[allow(dead_code)]
mod identity;

use std::io::Write as _;
use std::process::ExitCode;

use anyhow::Result;
use clap::Parser;

use crate::cli::{AskPriorityArg, Cli, Command, OutputMode};
use crate::questions::QuestionPriority;
use crate::ux::color::{detect, detect_stderr, paint_accent_glyph, ColorConfig, Tier};
use crate::ux::error::UmbodError;
use crate::ux::json::ErrEnvelope;
use crate::ux::render::doc::{Field, Severity};

fn main() -> ExitCode {
    let args = Cli::parse();
    let json = args.json;
    let no_color = args.no_color;
    match dispatch(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => format_error(&err, json, no_color),
    }
}

/// Format `err` to stderr per the leaf spec and return the
/// corresponding [`ExitCode`].
///
/// Resolution order:
/// 1. If the error chain contains a [`UmbodError`], use its `code()` and
///    `exit_code()`.
/// 2. Otherwise fall back to `E_INTERNAL` (exit code 15).
///
/// Human format: red gutter `▏` + `error[<code>]` (code in `c.halted`
/// red) + `: <message>`. JSON format:
/// `{"ok":false,"code":"<code>","error":"<message>"}` on a single line.
///
/// Colour is decided via [`detect_stderr`] so the decision follows the
/// actual writer (stderr), not stdout. The `--no-color` / `NO_COLOR` /
/// isatty(stderr) precedence chain is honoured.
///
/// Always succeeds — even if stderr is closed the [`ExitCode`] still
/// propagates the failure.
fn format_error(err: &anyhow::Error, json: bool, no_color: bool) -> ExitCode {
    let (code, exit_code) = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .map_or(("E_INTERNAL", 15_i32), |w| (w.code(), w.exit_code()));

    let message = format!("{err:#}");
    let stderr = std::io::stderr();
    let mut handle = stderr.lock();
    if json {
        let env = ErrEnvelope::new(code, message);
        let _ = writeln!(handle, "{}", env.to_line());
    } else {
        // Canon human form (Ch.4): red gutter ▏ + error[CODE] (code in
        // c.halted red) + message. Colour only via ux::color — no raw
        // escape bytes here.
        let color = detect_stderr(no_color);
        // Red gutter via Severity::Bad accent (colour authority: ux::color).
        let accent = Field::Severity {
            text: String::new(),
            severity: Severity::Bad,
        };
        let gutter = paint_accent_glyph(&accent, "▏", &color);
        // Code in c.halted (red, SGR 31).
        let code_painted = color.paint_tier(Tier::Bad, code);
        let _ = writeln!(handle, "{gutter} error[{code_painted}]: {message}");
    }
    let _ = handle.flush();

    // CAST: `exit_code` is i32 (a sentinel taxonomy < 16); ExitCode
    // takes u8. Both representations are well within u8 range; the
    // wrapping behaviour does not affect the values we ever emit.
    ExitCode::from(exit_code as u8)
}

/// Parse an optional `--author` override, surfacing `E_ARGUMENT` on
/// malformed input.
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`](crate::ux::error::UmbodError::InvalidArgument) (exit `E_ARGUMENT`) when the string
/// does not match `"Name <email>"`.
fn parse_author(
    arg: Option<String>,
) -> Result<Option<crate::identity::AuthorOverride>> {
    arg.map(|s| crate::identity::AuthorOverride::parse(&s))
        .transpose()
}

/// Fold `umbod ask`'s `--hard` shorthand and `--priority` flag into one
/// resolved [`QuestionPriority`] override.
///
/// `hard` and `priority` are mutually exclusive at the clap layer
/// (`Command::Ask::hard` carries `conflicts_with = "priority"`), so at
/// most one of them is ever set; `--hard` takes the same precedence
/// clap's `conflicts_with` would enforce if both were somehow present.
/// `None` means "no explicit override" — [`crate::commands::llm::ask`]
/// resolves that per-mode (create defaults to soft; revise leaves the
/// existing priority unchanged).
fn resolve_ask_priority(hard: bool, priority: Option<AskPriorityArg>) -> Option<QuestionPriority> {
    if hard {
        Some(QuestionPriority::Hard)
    } else {
        priority.map(|p| match p {
            AskPriorityArg::Hard => QuestionPriority::Hard,
            AskPriorityArg::Soft => QuestionPriority::Soft,
        })
    }
}

/// Dispatch a parsed [`Cli`] to its handler.
///
/// Split out from [`main`] so tests can call it directly without
/// spawning a child process.
///
/// `OutputMode` and `ColorConfig` are resolved exactly once here and
/// threaded to every handler so no command arm re-derives them.
/// Existing `--json`/`--no-color` paths continue to work because the
/// resolved values flow through the same parameters.
///
/// # Errors
///
/// Returns the handler's error verbatim. The top-level [`main`]
/// formats it via [`format_error`] before exiting; tests can inspect
/// the error chain directly.
fn dispatch(args: Cli) -> Result<()> {
    // Resolve output mode + color config exactly once. Every handler
    // receives these two values; no arm may inspect `args.json` or
    // `args.no_color` after this point.
    let mode: OutputMode = args.output_mode();
    let color: ColorConfig = detect(args.no_color);

    match args.command {
        // PI lifecycle
        Command::Init { topic_slug, author } => {
            let author = parse_author(author)?;
            commands::pi::init(&topic_slug, author.as_ref(), mode, &color)
        }
        Command::Pause { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::pause(&topic, author.as_ref(), mode, &color)
        }
        Command::Resume { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::resume(&topic, author.as_ref(), mode, &color)
        }
        Command::Reopen { topic, confirm, author } => {
            let author = parse_author(author)?;
            commands::pi::reopen(&topic, confirm, author.as_ref(), mode, &color)
        }
        Command::Close { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::close(&topic, author.as_ref(), mode, &color)
        }
        Command::Priority { topic, level, author } => {
            let author = parse_author(author)?;
            commands::pi::priority(&topic, level, author.as_ref(), mode, &color)
        }

        // PI read (shared)
        Command::Doctor => commands::doctor::run(mode, &color),

        Command::Status { detailed } => commands::pi::status(detailed, mode, &color),
        Command::Show { topic } => commands::pi::show(&topic, mode, &color),
        Command::Next { explain } => commands::pi::next(explain, mode, &color),
        Command::Validate { fix, confirm } => commands::pi::validate(fix, confirm, mode, &color),
        Command::Repair { topic, confirm } => commands::pi::repair(&topic, confirm, mode, &color),
        Command::Log { topic, cycle } => commands::shared::log(&topic, cycle, mode, &color),
        Command::SearchReports {
            query,
            topic,
            report_type,
        } => commands::pi::search_reports(&query, topic.as_deref(), report_type, mode, &color),

        // PI signaling
        Command::Ack { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::ack(&topic, author.as_ref(), mode, &color)
        }
        Command::Inbox {
            topic,
            append,
            re_cycle,
        } => commands::pi::inbox(&topic, &append, re_cycle, mode, &color),
        Command::Questions {
            topic,
            id,
            status,
            show,
            full,
        } => commands::shared::questions(
            topic.as_deref(),
            id.as_deref(),
            &status,
            show,
            full,
            mode,
            &color,
        ),
        Command::Answer {
            text,
            topic,
            id,
            replace,
            add,
            dismiss,
            clear,
        } => commands::pi::answer(
            &topic,
            &id,
            text.as_deref(),
            replace,
            add,
            dismiss,
            clear,
            mode,
            &color,
        ),

        // LLM cycle
        Command::Diff { topic, from, to } => commands::llm::diff(&topic, from, to, mode, &color),
        Command::BeginCycle {
            topic,
            resume,
            abort_prior,
            author,
        } => {
            let author = parse_author(author)?;
            commands::llm::begin_cycle(&topic, resume, abort_prior, author.as_ref(), mode, &color)
        }
        Command::FinishCycle {
            topic,
            outcome,
            next_decision,
            artifacts,
            roadmap_refs,
            escalation_reason,
            no_tag,
            author,
        } => {
            let author = parse_author(author)?;
            commands::llm::finish_cycle(
                &topic,
                outcome,
                &next_decision,
                &artifacts,
                &roadmap_refs,
                escalation_reason.as_deref(),
                no_tag,
                author.as_ref(),
                mode,
                &color,
            )
        }
        Command::AbortCycle { topic } => commands::llm::abort_cycle(&topic, mode, &color),

        // LLM signaling
        Command::Ask {
            topic,
            id,
            text,
            hard,
            revise,
            withdraw,
            priority,
        } => {
            let priority = resolve_ask_priority(hard, priority);
            commands::llm::ask(
                topic.as_deref(),
                id.as_deref(),
                text.as_deref(),
                revise,
                withdraw,
                priority,
                mode,
                &color,
            )
        }
        Command::InboxAck { topic, items, author } => {
            let author = parse_author(author)?;
            commands::llm::inbox_ack(&topic, &items, author.as_ref(), mode, &color)
        }

        // Projects (config/meta)
        Command::Project {
            name,
            add,
            remove,
            rename,
            reassign,
            confirm,
        } => commands::project::run(name, add, remove, rename, reassign, confirm, mode, &color),
        Command::Discover {
            path,
            recursive,
            confirm,
        } => commands::discover::run(path, recursive, confirm, mode, &color),
    }
}
