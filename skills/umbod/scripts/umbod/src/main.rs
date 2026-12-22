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
// Shared path-validation helpers (`absolutize`, `require_existing_dir`).
// Exposed via `lib.rs`, exercised by its own unit tests, and slated to
// replace the near-duplicate cwd-join logic in `config` and
// `commands::discover` in later leaves. `dead_code` suppression mirrors
// the other shared modules pending that call-site migration (out of
// scope for this leaf).
#[allow(dead_code)]
mod paths;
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
// The INBOX model (parse/render/digest/mint/mutate), shared by `inbox`,
// `inbox-ack` and `show`. Exposed via `lib.rs`.
mod inbox;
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
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, Result};
use clap::Parser;

use crate::cli::{AskPriorityArg, Cli, Command, OutputMode};
use crate::config::{ConfigError, ProjectRegistry};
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

/// Resolve the effective project root from `--project` / `--directory`.
///
/// Resolution order:
/// 1. `--project NAME` — look up `NAME` in the cross-project registry
///    (`~/.config/umbod/projects.toml`, via [`ProjectRegistry::load`])
///    and use its registered path. [`ProjectRegistry::add`] /
///    [`ProjectRegistry::reassign`] always absolutize before writing,
///    but nothing stops a hand-edited `projects.toml` from storing a
///    relative path anyway; a relative stored path here is absolutized
///    against [`crate::config::config_dir`] (the directory holding
///    `projects.toml` itself) — deliberately NOT the invoking cwd,
///    since `--project`'s entire purpose is to be invokable from
///    anywhere and cwd-anchoring would make a relative entry resolve
///    to a *different* root every time the caller happens to be
///    somewhere else, defeating that location-independence rather than
///    preserving it. `config_dir` is otherwise stable per machine/user
///    (it depends only on `UMBOD_CONFIG_DIR`/`XDG_CONFIG_HOME`/`$HOME`,
///    not on argv or cwd), so this is the one anchor available here
///    that is actually independent of the invoking cwd. An unknown
///    name is an error listing every currently registered name
///    (sorted — [`ProjectRegistry::list`] enumerates its backing
///    `BTreeMap` in key order).
/// 2. `--directory PATH` (only consulted when `--project` is absent):
///    - absent, or given as exactly `.` — resolves to
///      [`std::env::current_dir`], byte-identical to `umbod`'s
///      pre-Project-API behaviour.
///    - a relative `PATH` — joined onto [`std::env::current_dir`].
///    - an absolute `PATH` — used as-is.
///
/// `--project` takes precedence over `--directory` when both are
/// supplied, per the doc comments on [`Cli::project`] and
/// [`Cli::directory`].
///
/// Never called for `Command::Project`/`Command::Discover` — see the
/// `root` binding in [`dispatch`].
///
/// Once a candidate root is resolved (from any of the three sources
/// above), it must actually exist as a directory: the resolved path is
/// passed through [`crate::paths::require_existing_dir`], and any
/// failure there (missing path, or a path that is not a directory) is
/// mapped to [`UmbodError::NotFound`] (`E_NOTFOUND`, exit 4). This check
/// applies unconditionally — including for `Command::Init` and
/// `Command::Doctor` — because by the time either of those runs, the
/// repository root itself must already exist; only the `__threads__/`
/// subdirectory may still be missing, and that is a separate, narrower
/// check applied at the dispatch point (see [`dispatch`]), not here.
///
/// # Errors
///
/// Returns an error if the registry cannot be loaded, if `--project`
/// names a project that is not registered (the message lists every
/// known name), if [`crate::config::config_dir`] cannot be resolved
/// (only reachable for a relative registered `--project` path), if
/// [`std::env::current_dir`] fails for `--directory`/the default, or if
/// the resolved root does not exist or is not a directory
/// ([`UmbodError::NotFound`]).
fn resolve_project_root(args: &Cli) -> Result<PathBuf> {
    let resolved: PathBuf = if let Some(name) = &args.project {
        let registry = ProjectRegistry::load()?;
        match registry.get(name) {
            Some(entry) => entry.resolved_path()?,
            None => {
                let known: Vec<String> = registry.list().map(|(n, _)| n.to_owned()).collect();
                return Err(UmbodError::from(ConfigError::NotFound {
                    name: name.clone(),
                    known,
                })
                .into());
            }
        }
    } else {
        match &args.directory {
            None => std::env::current_dir().context("failed to read current working directory")?,
            Some(dir) if dir.as_os_str() == std::ffi::OsStr::new(".") => {
                std::env::current_dir().context("failed to read current working directory")?
            }
            Some(dir) if dir.is_absolute() => dir.clone(),
            Some(dir) => {
                let cwd = std::env::current_dir().context("failed to read current working directory")?;
                cwd.join(dir)
            }
        }
    };

    crate::paths::require_existing_dir(&resolved).map_err(|e| UmbodError::NotFound(e.to_string()).into())
}

/// Unwrap a `dispatch`-local `root`, for the arms that require it.
///
/// [`dispatch`] leaves `root` as `None` for exactly the two arms that
/// must never trigger [`resolve_project_root`] — `Command::Project`
/// and `Command::Discover` — and `Some` for every other arm. This is
/// only ever called from the latter, so the `None` case is a bug in
/// that arm/resolution pairing, not a runtime condition a caller can
/// hit by passing any CLI input.
///
/// # Panics
///
/// Panics if `root` is `None`.
fn require_root(root: &Option<PathBuf>) -> &std::path::Path {
    root.as_deref()
        .expect("root must be resolved for every command except Project/Discover")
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
/// The project root is resolved exactly once too, but NOT
/// unconditionally: [`resolve_project_root`] is skipped entirely for
/// `Command::Project` and `Command::Discover` (see the comment at the
/// `root` binding below), because those two act on the cross-project
/// registry under `~/.config/umbod` — not a project root — and take
/// their own explicit paths. Running resolution for them anyway would
/// make an unrelated `--project`/`--directory` problem (an unknown
/// registry name, an unreadable cwd) fail a command that never needed
/// either. Every other PI/LLM/shared handler receives the resolved
/// root via [`require_root`] as its first argument instead of
/// resolving the cwd itself.
///
/// Once a root is resolved, a second, separate check runs: the root
/// must look like a genuine umbod project, i.e. contain a
/// `__threads__/` directory ([`topics::is_umbod_project`]). This is
/// carved out for FOUR arms, not just the two above:
/// - `Command::Project` / `Command::Discover` — never resolve a root at
///   all (see above), so this check cannot run for them either.
/// - `Command::Init` — this is the command that *creates* `__threads__/`
///   in a fresh project; requiring it to already exist would make
///   `umbod init` unable to ever succeed on a brand-new root.
/// - `Command::Doctor` — its own contract never depended on
///   `__threads__/` existing (see its module doc), so gating it here
///   would wrongly block a diagnostic command meant to run against a
///   not-yet-initialized root.
///
/// Every other command still requires a resolved root (via
/// [`require_root`]) AND a genuine `__threads__/` under it.
///
/// # Errors
///
/// Returns the handler's error verbatim — including from
/// [`resolve_project_root`] itself, e.g. an unknown `--project` name or
/// a resolved root that does not exist, for every arm except
/// `Project`/`Discover` (which never call it) — and, for every arm
/// except `Init`/`Doctor`/`Project`/`Discover`, an
/// [`UmbodError::InvalidArgument`] (`E_ARGUMENT`, exit 8) when the
/// resolved root exists but is not a genuine umbod project (no
/// `__threads__/`). The top-level [`main`] formats it via
/// [`format_error`] before exiting; tests can inspect the error chain
/// directly.
fn dispatch(args: Cli) -> Result<()> {
    // Resolve output mode and color config exactly once. No arm may
    // inspect `args.json` / `args.no_color` after this point.
    let mode: OutputMode = args.output_mode();
    let color: ColorConfig = detect(args.no_color);

    // Resolve the project root exactly once — except for `Project` and
    // `Discover`, which must do NO resolution work at all (no registry
    // load, no `current_dir` read): they act on the cross-project
    // registry, not a project root, and take their own explicit paths.
    // `root` stays `None` for those two arms; every other arm unwraps
    // it via `require_root`.
    let root = if matches!(args.command, Command::Project { .. } | Command::Discover { .. }) {
        None
    } else if matches!(args.command, Command::List) {
        // `list` acts on the cross-project registry, so the resolved
        // root only feeds the `(here)` marker and the `__threads__` gate
        // below is skipped. An EXPLICIT `--project`/`--directory` that
        // fails to resolve (unknown name, missing dir) is still a user
        // error and propagates like on every other command; only an
        // implicit cwd that cannot be read degrades to "no marker".
        if args.project.is_some() || args.directory.is_some() {
            Some(resolve_project_root(&args)?)
        } else {
            resolve_project_root(&args).ok()
        }
    } else {
        Some(resolve_project_root(&args)?)
    };

    // Second, separate check: the resolved root must be a genuine
    // umbod project (a `__threads__/` directory under it) — but NOT
    // for `Init` (which creates `__threads__/`), `Doctor` (whose
    // contract never depended on it), or `Project`/`Discover` (which
    // never resolved a root above). Every other arm is rejected here,
    // before its handler ever runs, when the root exists but is not
    // yet an umbod project.
    if let Some(root) = &root {
        let skip_threads_check = matches!(
            args.command,
            Command::Init { .. }
                | Command::Doctor { .. }
                | Command::Project { .. }
                | Command::Discover { .. }
                | Command::List
        );
        if !skip_threads_check && !topics::is_umbod_project(root) {
            return Err(UmbodError::InvalidArgument(format!(
                "`{}` is not an umbod project (no __threads__/ found)",
                root.display()
            ))
            .into());
        }
    }

    match args.command {
        // PI lifecycle
        Command::Init { topic_slug, author } => {
            let author = parse_author(author)?;
            commands::pi::init(require_root(&root), &topic_slug, author.as_ref(), mode, &color)
        }
        Command::Pause { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::pause(require_root(&root), &topic, author.as_ref(), mode, &color)
        }
        Command::Resume { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::resume(require_root(&root), &topic, author.as_ref(), mode, &color)
        }
        Command::Reopen { topic, confirm, author } => {
            let author = parse_author(author)?;
            commands::pi::reopen(require_root(&root), &topic, confirm, author.as_ref(), mode, &color)
        }
        Command::Close { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::close(require_root(&root), &topic, author.as_ref(), mode, &color)
        }
        Command::Priority { topic, level, author } => {
            let author = parse_author(author)?;
            commands::pi::priority(require_root(&root), &topic, level, author.as_ref(), mode, &color)
        }

        // PI read (shared)
        Command::Doctor { offline } => commands::doctor::run(require_root(&root), mode, &color, offline),

        Command::Status { detailed } => commands::pi::status(require_root(&root), detailed, mode, &color),
        Command::Show { topic } => commands::pi::show(require_root(&root), &topic, mode, &color),
        Command::Next { explain } => commands::pi::next(require_root(&root), explain, mode, &color),
        Command::Validate => commands::pi::validate(require_root(&root), mode, &color),
        Command::Log { topic, cycle } => commands::shared::log(require_root(&root), &topic, cycle, mode, &color),
        Command::SearchReports {
            query,
            topic,
            report_type,
        } => commands::pi::search_reports(require_root(&root), &query, topic.as_deref(), report_type, mode, &color),

        // PI signaling
        Command::Ack { topic, author } => {
            let author = parse_author(author)?;
            commands::pi::ack(require_root(&root), &topic, author.as_ref(), mode, &color)
        }
        Command::Inbox {
            text,
            topic,
            id,
            add,
            replace,
            remove,
            re_cycle,
            append,
        } => {
            // Legacy shape `inbox <topic> --append TEXT`: the topic is
            // `-t` or else the positional; the text is the `--append`
            // value. clap already refused `--append` with `-i`/modes.
            let (topic, mutation) = if let Some(appended) = append {
                if topic.is_some() && text.is_some() {
                    return Err(UmbodError::InvalidArgument(
                        "inbox --append takes TEXT from --append; drop the positional".to_owned(),
                    )
                    .into());
                }
                let topic = topic.or(text).ok_or_else(|| {
                    UmbodError::InvalidArgument("inbox --append requires a topic".to_owned())
                })?;
                eprintln!(
                    "note: `umbod inbox <topic> --append TEXT` is the legacy form; \
                     use `umbod inbox -t <topic> TEXT`"
                );
                let mutation = commands::pi::inbox::build_mutation(Some(&appended), None, false, false, false, re_cycle)?;
                (topic, mutation)
            } else {
                let mutation = commands::pi::inbox::build_mutation(text.as_deref(), id.as_deref(), add, replace, remove, re_cycle)?;
                let topic = topic.ok_or_else(|| {
                    UmbodError::InvalidArgument("inbox requires -t/--topic".to_owned())
                })?;
                (topic, mutation)
            };
            commands::pi::inbox(require_root(&root), &topic, mutation, mode, &color)
        }
        Command::Questions {
            topic,
            id,
            status,
            show,
            full,
        } => commands::shared::questions(
            require_root(&root),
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
            require_root(&root),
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
        Command::Diff { topic, from, to } => commands::llm::diff(require_root(&root), &topic, from, to, mode, &color),
        Command::BeginCycle {
            topic,
            resume,
            abort_prior,
            author,
        } => {
            let author = parse_author(author)?;
            commands::llm::begin_cycle(
                require_root(&root),
                &topic,
                resume,
                abort_prior,
                author.as_ref(),
                mode,
                &color,
            )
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
                require_root(&root),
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
        Command::AbortCycle { topic } => commands::llm::abort_cycle(require_root(&root), &topic, mode, &color),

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
                require_root(&root),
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
            commands::llm::inbox_ack(require_root(&root), &topic, &items, author.as_ref(), mode, &color)
        }

        // Projects (config/meta) — act on the cross-project registry
        // under `~/.config/umbod`, not a project root; deliberately do
        // NOT take `root` (which is `None` here — see the `root`
        // binding above).
        //
        // `List` is the one exception that DOES take `root`: it is
        // `Some`/`None` depending on whether resolution succeeded (see
        // the `root` binding above), used only for the `(here)` marker.
        Command::List => commands::list::run(root.as_deref(), mode, &color),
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
            jobs,
            confirm,
        } => commands::discover::run(path, recursive, jobs, confirm, mode, &color),
    }
}

#[cfg(test)]
mod resolve_project_root_tests {
    use super::*;

    /// Serializes every test in this module that sets `UMBOD_CONFIG_DIR`
    /// (consulted by [`ProjectRegistry::load`] via the `--project`
    /// path). This is [`crate::config::ENV_GUARD`] itself, not a second
    /// independent `Mutex` — `main.rs` declares `mod config;`, so
    /// `config::tests` and this module compile into the *same*
    /// bin-target test binary and both mutate the same process-global
    /// `UMBOD_CONFIG_DIR`; two separate mutexes would not serialize
    /// against each other and the two test modules would race (observed
    /// directly before this was switched to the shared guard).
    use crate::config::ENV_GUARD;

    /// Snapshots `UMBOD_CONFIG_DIR` on construction and restores it (set
    /// back, or removed if it was unset) on drop, including on an early
    /// return via `?` or a panicking assertion — mirrors
    /// `config::tests::EnvVarScope`, scoped to just this one var since
    /// only the `--project` branch of [`resolve_project_root`] ever
    /// reads it.
    struct ConfigDirScope {
        saved: Option<std::ffi::OsString>,
    }

    impl ConfigDirScope {
        /// Always sets `UMBOD_CONFIG_DIR` to `dir` (never leaves it
        /// untouched) so every test in this module runs against an
        /// isolated tempdir instead of a real `~/.config/umbod`.
        fn set(dir: &std::path::Path) -> Self {
            let saved = std::env::var_os("UMBOD_CONFIG_DIR");
            std::env::set_var("UMBOD_CONFIG_DIR", dir);
            Self { saved }
        }
    }

    impl Drop for ConfigDirScope {
        fn drop(&mut self) {
            match &self.saved {
                Some(val) => std::env::set_var("UMBOD_CONFIG_DIR", val),
                None => std::env::remove_var("UMBOD_CONFIG_DIR"),
            }
        }
    }

    /// Build a minimal [`Cli`] fixture with the given `directory` /
    /// `project` override and every other field at its default. The
    /// subcommand is arbitrary (`Command::Doctor`, whose only field is
    /// `offline`) since [`resolve_project_root`] never inspects `command`.
    fn cli_with(directory: Option<PathBuf>, project: Option<String>) -> Cli {
        Cli {
            no_color: false,
            json: false,
            format: crate::cli::OutputFormat::Human,
            directory,
            project,
            command: Command::Doctor { offline: false },
        }
    }

    #[test]
    fn defaults_to_current_dir_when_neither_flag_given() {
        let args = cli_with(None, None);
        let resolved = resolve_project_root(&args).expect("resolve");
        let expected = std::env::current_dir().expect("cwd");
        assert_eq!(resolved, expected);
    }

    #[test]
    fn directory_dot_resolves_to_current_dir() {
        let args = cli_with(Some(PathBuf::from(".")), None);
        let resolved = resolve_project_root(&args).expect("resolve");
        let expected = std::env::current_dir().expect("cwd");
        assert_eq!(resolved, expected);
    }

    #[test]
    fn relative_directory_is_joined_onto_current_dir() {
        // `resolve_project_root` now requires the resolved root to
        // actually exist (see its doc comment), so this must name a
        // relative path that is genuinely a directory under the test
        // process's cwd — `src` is guaranteed to exist there since
        // `cargo test`'s cwd is this crate's own root.
        let args = cli_with(Some(PathBuf::from("src")), None);
        let resolved = resolve_project_root(&args).expect("resolve");
        let expected = std::env::current_dir().expect("cwd").join("src");
        assert_eq!(resolved, expected);
    }

    #[test]
    fn absolute_directory_is_used_as_is() {
        // Must be a real, existing directory now that
        // `resolve_project_root` requires the resolved root to exist.
        let dir = tempfile::tempdir().expect("tempdir");
        let abs = dir.path().to_path_buf();
        let args = cli_with(Some(abs.clone()), None);
        let resolved = resolve_project_root(&args).expect("resolve");
        assert_eq!(resolved, abs);
    }

    #[test]
    fn project_overrides_directory_when_both_are_given() {
        let _lock = ENV_GUARD.lock().unwrap();
        let dir = tempfile::tempdir().expect("tempdir");
        let _scope = ConfigDirScope::set(dir.path());

        // The registered `alpha` path must both exist (resolve_project_root's
        // requirement) and look like a genuine umbod project (ProjectRegistry::add's
        // requirement) — a fictional `/abs/alpha-project` or a bare tempdir with no
        // `__threads__/` would now fail at `.add(...)` before this test even reaches
        // `resolve_project_root`. The decoy `--directory` path deliberately stays
        // nonexistent ("/should/be/ignored") since it must never be resolved/checked
        // at all when `--project` wins.
        let alpha_project = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(alpha_project.path().join("__threads__")).unwrap();

        let mut registry = ProjectRegistry::load().expect("load empty registry");
        registry
            .add("alpha", alpha_project.path().to_path_buf())
            .expect("add");
        registry.save().expect("save");

        let args = cli_with(
            Some(PathBuf::from("/should/be/ignored")),
            Some("alpha".to_owned()),
        );
        let resolved = resolve_project_root(&args).expect("resolve");
        assert_eq!(
            resolved,
            alpha_project.path(),
            "--project must win over a simultaneously-passed --directory"
        );
    }

    #[test]
    fn unknown_project_name_errors_listing_known_names() {
        let _lock = ENV_GUARD.lock().unwrap();
        let dir = tempfile::tempdir().expect("tempdir");
        let _scope = ConfigDirScope::set(dir.path());

        let alpha_project = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(alpha_project.path().join("__threads__")).unwrap();
        let beta_project = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(beta_project.path().join("__threads__")).unwrap();

        let mut registry = ProjectRegistry::load().expect("load empty registry");
        registry.add("alpha", alpha_project.path().to_path_buf()).expect("add");
        registry.add("beta", beta_project.path().to_path_buf()).expect("add");
        registry.save().expect("save");

        let args = cli_with(None, Some("does-not-exist".to_owned()));
        let err = resolve_project_root(&args).expect_err("unknown project must error");
        let msg = err.to_string();
        assert!(
            msg.contains("alpha") && msg.contains("beta"),
            "error must list every known project name; got: {msg}"
        );
    }
}
