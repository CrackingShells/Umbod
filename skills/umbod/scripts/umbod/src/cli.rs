//! `umbod` clap CLI surface.
//!
//! Defines the top-level [`Cli`] parser plus the [`Command`] enum covering
//! every subcommand from the design plan (see R01 in the campaign roadmap).
//! Subcommands are grouped via clap `next_help_heading` into five audience
//! buckets visible in `umbod --help`:
//!
//! - PI lifecycle
//! - PI read
//! - PI signaling
//! - LLM cycle
//! - LLM signaling
//!
//! At scaffold time every variant dispatches to a handler stub that prints
//! `not yet implemented: <subcommand>` and exits 0. Business logic lands in
//! later leaf tasks.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};

/// Output format selected via `--format` or the legacy `--json` alias.
///
/// The resolved variant drives the output code path in every handler:
/// [`OutputMode::Json`] → compact JSON envelope; [`OutputMode::Llm`] →
/// falls back to human until sweep leaves implement LLM-specific prose;
/// [`OutputMode::Human`] (default) → ANSI-capable terminal output.
// EXHAUSTIVE: three modes are the stable contract; a new mode (e.g.
// `csv`) requires a deliberate UX amendment, not a silent extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Human-readable, ANSI-coloured output (default).
    Human,
    /// Machine-readable, single-line compact JSON envelopes.
    Json,
    /// LLM-optimised Markdown prose (falls back to human until sweep
    /// leaves implement it).
    Llm,
}

/// Resolved output mode threading through every handler.
///
/// Constructed once in `main.rs::dispatch` via [`Cli::output_mode`] and
/// passed to every command handler. Handlers must not inspect `--json`
/// or `--format` directly after this point.
// EXHAUSTIVE: mirrors `OutputFormat` exactly; kept as a separate type so
// the CLI surface and the internal dispatch surface can evolve
// independently if needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    /// Human-readable terminal output.
    Human,
    /// Compact JSON envelope output.
    Json,
    /// LLM-optimised Markdown output (falls back to human).
    Llm,
}

/// Full provenance version string baked in at compile time.
///
/// Shape: `0.1.0 (sha, date)` for a clean tree, or
/// `0.1.0 (sha, date, dirty)` when there were uncommitted changes at
/// build time.  `UMBOD_VERSION` is emitted by `build.rs` so it carries
/// the git SHA and ISO-8601 timestamp alongside the crate semver.
/// This constant is used as the clap `long_version` so `umbod --version`
/// always surfaces the commit the binary was built from.
const UMBOD_VERSION: &str = env!("UMBOD_VERSION");

/// Top-level `umbod` argument parser.
///
/// Carries global flags shared by every subcommand:
/// - `--no-color`: disables ANSI colors regardless of terminal capability.
/// - `--json`: switches mutating-command summaries to machine-readable JSON
///   (back-compat alias for `--format json`).
/// - `-F/--format`: selects the output mode (`human` / `json` / `llm`);
///   defaults to `human`. `--json` wins when both are present.
/// - `-C/--directory`: root directory to operate on (default `.`).
/// - `-p/--project`: named project from the cross-project registry
///   (`~/.config/umbod/projects.toml`); when given, it overrides
///   `--directory`. Both flags are resolved once, in
///   `main::dispatch`, via `main::resolve_project_root` — for every
///   subcommand except `project` and `discover`, which act on the
///   registry itself rather than a project root and never resolve
///   either flag.
#[derive(Debug, Parser)]
#[command(
    name = "umbod",
    version,
    long_version = UMBOD_VERSION,
    about = "umbod CLI: enforces the topic FSM and folder protocol",
    long_about = "umbod algorithmically enforces the umbod state machine, \
                  folder protocol, and cycle invariants so the LLM does not \
                  have to internalize them. Commands are grouped by audience \
                  (PI / LLM) in --help.",
    propagate_version = true
)]
pub struct Cli {
    /// Disable ANSI color output even when the terminal supports it.
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Emit machine-readable JSON instead of human-formatted summaries.
    ///
    /// Back-compat alias for `--format json`. When both `--json` and
    /// `--format` are supplied, `--json` wins.
    #[arg(long, global = true)]
    pub json: bool,

    /// Select the output mode (`human` / `json` / `llm`).
    ///
    /// Defaults to `human`. `--json` is an alias for `--format json` and
    /// takes precedence when both flags are present.
    #[arg(short = 'F', long, global = true, value_enum, default_value = "human")]
    pub format: OutputFormat,

    /// Root directory to operate on (default: `.`).
    ///
    /// Overridden by `--project` when both are supplied. Resolved once
    /// in `main::dispatch` via `main::resolve_project_root` for every
    /// subcommand except `project` and `discover` (see [`Command::Project`]
    /// / [`Command::Discover`]), which never consult this flag.
    #[arg(short = 'C', long, global = true)]
    pub directory: Option<PathBuf>,

    /// Named project from the cross-project registry
    /// (`~/.config/umbod/projects.toml`). Overrides `--directory` when
    /// both are supplied. Resolved once in `main::dispatch` via
    /// `main::resolve_project_root` for every subcommand except
    /// `project` and `discover` (see [`Command::Project`] /
    /// [`Command::Discover`]), which never consult this flag.
    #[arg(short = 'p', long, global = true)]
    pub project: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// Resolve the effective [`OutputMode`] from `--json` and `--format`.
    ///
    /// Resolution order:
    /// 1. `--json` (back-compat alias) → `OutputMode::Json`.
    /// 2. `--format json` → `OutputMode::Json`.
    /// 3. `--format llm` → `OutputMode::Llm`.
    /// 4. Default (`--format human`) → `OutputMode::Human`.
    ///
    /// This is the single place that consumes both flags; handlers receive
    /// only the resolved [`OutputMode`].
    #[must_use]
    pub fn output_mode(&self) -> OutputMode {
        if self.json || matches!(self.format, OutputFormat::Json) {
            return OutputMode::Json;
        }
        match self.format {
            OutputFormat::Llm => OutputMode::Llm,
            OutputFormat::Human | OutputFormat::Json => OutputMode::Human,
        }
    }
}

/// Outcome of an LLM cycle, recorded in the cycle's HANDOFF and surfaced in
/// `umbod status`.
///
/// Mirrors the four legal `--outcome` values from the design plan's
/// `umbod finish-cycle` invocation. Doubles as the YAML enum serialised
/// into `HANDOFF.md` frontmatter — `serde(rename_all = "kebab-case")`
/// guarantees `proposed-resolution` / `blocked-on-questions` on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
// EXHAUSTIVE: closed set fixed by the design plan's `finish-cycle` contract;
// adding a new outcome is a deliberate FSM change, not a forward-compat
// extension point.
pub enum CycleOutcome {
    /// Cycle ended cleanly with more work expected on this topic.
    Open,
    /// Cycle proposes a resolution; PI must still flip `state: closed`.
    ProposedResolution,
    /// Cycle is blocked on open QUESTIONS; LLM exits without further work.
    BlockedOnQuestions,
    /// Promote-to-Code or other irreversible-action trigger fired.
    Escalated,
}

/// Topic priority bucket settable via `umbod priority`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
// EXHAUSTIVE: priority is a deliberately small fixed enumeration.
pub enum PriorityLevel {
    High,
    Normal,
    Low,
}

/// `--priority` value for `umbod ask`'s create/`--revise` modes.
///
/// Deliberately CLI-local rather than deriving `ValueEnum` directly on
/// [`crate::questions::QuestionPriority`]: this module is the crate's
/// one blessed `clap`-dependency boundary (mirroring [`CycleOutcome`],
/// which plays the same role for the cycle-outcome domain type) — the
/// business-logic modules under `commands/` and `questions.rs` stay
/// `clap`-free. [`crate::commands::llm::ask`] maps this 1:1 onto
/// `QuestionPriority`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
// EXHAUSTIVE: mirrors QuestionPriority's closed hard/soft taxonomy.
pub enum AskPriorityArg {
    Hard,
    Soft,
}

/// Filter for `umbod search-reports --type`. Stub set; the writing-reports
/// extension owns the canonical taxonomy and will be wired in a later leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
// EXHAUSTIVE: scaffold-time placeholder; the writing-reports extension
// defines the authoritative type set in a later leaf.
pub enum ReportType {
    Analysis,
    Issue,
    Test,
    Knowledge,
}

/// Status filter value for `umbod questions --status`.
///
/// Comma-separated and/or repeatable on the command line (e.g.
/// `--status open,answered` or `--status open --status answered`);
/// `All` is a convenience alias that expands to all three real statuses
/// — it is never itself a [`crate::questions::QuestionStatus`] variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
// EXHAUSTIVE: mirrors QuestionStatus's closed 3-way taxonomy plus the
// `all` convenience alias; a new question status is a deliberate model
// change that must extend both enums together.
pub enum QuestionStatusArg {
    Open,
    Answered,
    Dismissed,
    /// Expands to `open` + `answered` + `dismissed`.
    All,
}

/// Render axis for `umbod questions --show`: which half of the
/// question/answer pair to render. A RENDER filter only — never drops a
/// row, never rejects a `--status` combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
// EXHAUSTIVE: pair/question/answer is the closed 3-way render axis
// fixed by the leaf spec; a fourth mode is a deliberate UX change.
pub enum ShowArg {
    /// Show both the question and the answer (default).
    Pair,
    /// Show only the question.
    Question,
    /// Show only the answer.
    Answer,
}

/// Every subcommand surfaced by the `umbod` binary.
///
/// Variant names are PascalCase; clap converts them to kebab-case on the
/// command line (e.g. `BeginCycle` → `begin-cycle`).
#[derive(Debug, Subcommand)]
// EXHAUSTIVE: the subcommand set is the public CLI contract; new variants
// are deliberate UX additions, not forward-compat hooks.
pub enum Command {
    // ----- PI lifecycle -----
    /// Scaffold a new topic directory, branch, and worktree.
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Scaffold a new topic")]
    Init {
        /// Topic slug (kebab-case, used for branch and worktree names).
        topic_slug: String,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Pause an active topic so it is skipped by topic selection.
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Pause a topic")]
    Pause {
        topic: String,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Resume a paused or stalled topic.
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Resume paused/stalled")]
    Resume {
        topic: String,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Reopen a closed topic; `--confirm` is required to prevent accidents.
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Reopen a closed topic")]
    Reopen {
        topic: String,
        /// Required acknowledgement that reopen is intentional.
        #[arg(long)]
        confirm: bool,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Close a topic; prompts if the topic was recently active.
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Close a topic")]
    Close {
        topic: String,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Update a topic's priority (`high` / `normal` / `low`).
    #[command(next_help_heading = "PI lifecycle", about = "[PI] Set topic priority")]
    Priority {
        topic: String,
        #[arg(value_enum)]
        level: PriorityLevel,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    // ----- Shared / PI read -----
    /// Diagnose the install, its update status and environment sanity.
    ///
    /// Reports how this binary was installed (crates.io, a local build, or
    /// unknown), whether a newer release exists, and environment sanity (PI
    /// branch, agent identity, current branch). A local build is compared
    /// with the HEAD of its source directory; a registry install has no
    /// source tree, so it asks the crates.io index for a newer release
    /// instead (3 second timeout; unreachable is a warning, never a failure).
    /// Exits 0 when healthy, when the only issue is a dirty-tree warning, or
    /// for any registry install; exits non-zero when a local build is stale
    /// or its source directory is unknown.
    #[command(
        next_help_heading = "PI read",
        about = "[Shared] Diagnose the install, update status and environment"
    )]
    Doctor {
        /// Skip the crates.io lookup; make no network call.
        #[arg(
            short = 'O',
            long,
            env = "UMBOD_OFFLINE",
            value_parser = clap::builder::FalseyValueParser::new()
        )]
        offline: bool,
    },

    /// Per-topic dashboard ("the morning-coffee command").
    #[command(
        next_help_heading = "PI read",
        about = "[PI] Per-topic dashboard of one project (zoom in: show <topic>)"
    )]
    Status {
        /// Include per-topic STATUS frontmatter.
        #[arg(short = 'd', long)]
        detailed: bool,
    },

    /// Show full STATUS, latest cycle outcome, open questions, recent commits.
    #[command(
        next_help_heading = "PI read",
        about = "[PI] Full topic detail — the innermost rung of list -> status -> show"
    )]
    Show { topic: String },

    /// Predict which topic the LLM will pick as the next selection target.
    #[command(next_help_heading = "PI read", about = "[PI] Predict next selection target")]
    Next {
        /// Print the ranking inputs and per-candidate selection rationale.
        #[arg(short = 'e', long)]
        explain: bool,
    },

    /// Validate every topic (read-only; exits 1 on violations).
    #[command(next_help_heading = "PI read", about = "[PI/Shared] Validate topics")]
    Validate,

    /// Render WORKLOG/HANDOFF for a cycle without filesystem navigation.
    #[command(next_help_heading = "PI read", about = "[Shared] Render cycle WORKLOG/HANDOFF")]
    Log {
        topic: String,
        /// Specific cycle number; default = latest cycle.
        #[arg(short = 'c', long)]
        cycle: Option<u32>,
    },

    /// Search `__reports__/` by free-text query, optionally filtered.
    #[command(next_help_heading = "PI read", about = "[Shared] Search __reports__/")]
    SearchReports {
        query: String,
        #[arg(short = 't', long)]
        topic: Option<String>,
        #[arg(long, value_enum, name = "type")]
        report_type: Option<ReportType>,
    },

    // ----- PI signaling -----
    /// "I reviewed, looks good, continue" — needs-pi-review → pi-reviewed.
    #[command(next_help_heading = "PI signaling", about = "[PI] Acknowledge a cycle")]
    Ack {
        topic: String,
        /// Override the commit author as `"Name <email>"` (default: git `user.*`).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Write to INBOX.md: add a new entry, or edit/remove a keyed one.
    ///
    /// Same grammar as `umbod answer`: `-t/--topic PATTERN` (resolved to
    /// exactly one topic), positional `TEXT`, `-i/--id KEY`, and one of
    /// the bare-boolean modes `--add` / `--replace` / `--remove`.
    ///
    /// - **New** (default, no mode flag): appends a new entry, minting
    ///   the next `N-` key (`max+1` of the live keys).
    /// - **Add** (`--add -i KEY`): appends `TEXT` to that entry's body.
    /// - **Replace** (`--replace -i KEY`): replaces that entry's body.
    /// - **Remove** (`--remove -i KEY`): deletes that entry.
    ///
    /// Key and timestamp stay intact under `--add` and `--replace`.
    /// `--re-cycle N` marks a new or replaced body as `re: cycle-N`.
    #[command(
        next_help_heading = "PI signaling",
        about = "[PI] Write to INBOX: add an entry, or --add/--replace/--remove a keyed one",
        long_about = "Write to INBOX.md: add a new entry, or edit/remove a keyed one.\n\
                      \n\
                      Same grammar as `umbod answer`: -t/--topic PATTERN (resolves to exactly one \
                      topic; an ambiguous pattern lists the candidates), positional TEXT, -i/--id \
                      KEY, and one of --add / --replace / --remove.\n\
                      \n\
                      - (default) TEXT: append a new entry, minting the next N- key (max+1).\n  \
                      - --add -i KEY TEXT: append TEXT to that entry's body.\n  \
                      - --replace -i KEY TEXT: replace that entry's body.\n  \
                      - --remove -i KEY: delete that entry (TEXT is forbidden).\n\
                      \n\
                      Key and timestamp stay intact under --add and --replace. -i takes an exact \
                      key (N-001; unpadded forms like N-1 canonicalize to N-001); an unknown key is \
                      an error naming it. --re-cycle N marks a new or replaced body as \
                      `re: cycle-N` and is refused with --add / --remove. TEXT must not be empty."
    )]
    Inbox {
        /// Entry text. Required unless `--remove`; forbidden with `--remove`.
        text: Option<String>,
        /// Topic pattern; must resolve to exactly one topic.
        #[arg(short = 't', long = "topic")]
        topic: Option<String>,
        /// Exact entry key (`N-001`; unpadded forms like `N-1`
        /// canonicalize to `N-001`). Required by `--add`/`--replace`/
        /// `--remove`; rejected when minting a new entry.
        #[arg(short = 'i', long = "id", requires = "inbox_mode")]
        id: Option<String>,
        /// Append TEXT to an existing entry's body.
        #[arg(long, group = "inbox_mode", requires = "id")]
        add: bool,
        /// Replace an existing entry's body entirely.
        #[arg(long, group = "inbox_mode", requires = "id")]
        replace: bool,
        /// Delete an existing entry.
        #[arg(long, group = "inbox_mode", requires = "id")]
        remove: bool,
        /// Mark a new or replaced body as `re: cycle-N` (refused with
        /// `--add`/`--remove`).
        #[arg(long, conflicts_with_all = ["add", "remove"])]
        re_cycle: Option<u32>,
        /// Legacy shape `umbod inbox <topic> --append TEXT`; prefer
        /// `umbod inbox -t <topic> TEXT`.
        #[arg(
            short = 'a',
            long,
            hide = true,
            conflicts_with_all = ["id", "add", "replace", "remove"]
        )]
        append: Option<String>,
    },

    /// Cross-topic question dashboard (read-only).
    ///
    /// Renders the digest (bare invocation) or a flat filtered table
    /// (`-t`/`-i`/`-s`/`--show`, freely combinable). Pass `-f/--full`
    /// for a per-question card reading view instead of the table — `--show`
    /// narrows the cards the same way it narrows the table (human output
    /// only; `--json` / `--format llm` are unaffected).
    ///
    /// Mutating a question (answering, dismissing, revising) lives in the
    /// `umbod answer` / `umbod ask` verbs, not here.
    #[command(
        next_help_heading = "PI signaling",
        about = "[Shared] Question dashboard (read-only)",
        long_about = "Cross-topic question dashboard (read-only).\n\
                      \n\
                      - Bare invocation → digest (per-topic grouping, next_decision, open Qs).\n\
                      - Any of -t/-i/-s/--show → flat filtered table.\n\
                      - -f/--full → per-question cards instead of the table. Composes with\n\
                      -t/-i/-s for filtering; --show narrows the cards the same way it\n\
                      narrows the table — `--show question` keeps the prompt only, `--show\n\
                      answer` keeps the answer (or its placeholder) plus the dismissal reason,\n\
                      which travels with the answer half. --json and --format llm are\n\
                      byte-identical across --show and --full.\n\
                      \n\
                      Mutating a question (answer / dismiss / revise) is done via the\n\
                      `umbod answer` / `umbod ask` verbs, not this command."
    )]
    Questions {
        /// Restrict to topics matching a pattern (glob with `*`/`?`, else
        /// substring) via `-t/--topic PATTERN`.
        #[arg(short = 't', long = "topic")]
        topic: Option<String>,
        /// Restrict to questions whose id matches a pattern (glob with
        /// `*`/`?`, else exact-or-prefix against the zero-padded id) via
        /// `-i/--id PATTERN`. A bare `Q-1` is a literal PREFIX here (it
        /// selects the `Q-1xx` range, not `Q-001`) — unlike `umbod
        /// answer`/`umbod ask`'s `-i`, which canonicalizes `Q-1` to the
        /// exact id `Q-001`. If this empties the result AND padding the
        /// pattern would land on a real, currently-visible question, the
        /// empty-result banner names it (`did you mean Q-001?`); it
        /// stays silent when no padding would help or the padded id is
        /// hidden by `-s/--status`/`-t`.
        #[arg(short = 'i', long = "id")]
        id: Option<String>,
        /// Restrict to one or more statuses; comma-separated and/or
        /// repeatable (e.g. `--status open,answered`). Default (unset)
        /// is `open`. `all` expands to open+answered+dismissed.
        #[arg(short = 's', long = "status", value_delimiter = ',')]
        status: Vec<QuestionStatusArg>,
        /// Choose what to render: the question+answer pair (default),
        /// only the question, or only the answer. A render filter only —
        /// never drops a row.
        #[arg(long = "show")]
        show: Option<ShowArg>,
        /// Render matching questions as full-prompt reading cards instead
        /// of the flat table. `--show` narrows the cards the same way it
        /// narrows the table (human output only; `--json` / `--format llm`
        /// are byte-identical with or without this flag).
        #[arg(short = 'f', long)]
        full: bool,
    },

    /// Answer, replace, dismiss, or clear a question — the PI-facing
    /// question mutation verb.
    ///
    /// Exactly one mode applies per invocation: the default (fill an
    /// open question's empty answer block), `--replace` (overwrite an
    /// existing answer), `--add` (append to an existing answer),
    /// `--dismiss` (write a dismissal tombstone), or `--clear` (remove
    /// the dismissal tombstone if present, else the answer). `TEXT` is
    /// required for every mode except `--dismiss`/`--clear` (optional
    /// reason there) and is forbidden with `--clear`.
    #[command(
        next_help_heading = "PI signaling",
        about = "[PI] Answer/replace/dismiss/clear a question",
        long_about = "Answer, replace, dismiss, or clear a question.\n\
                      \n\
                      Exactly one mode applies per invocation:\n  \
                      - (default) fill an open question's empty answer block\n  \
                      - --replace  overwrite an existing answer\n  \
                      - --add      append to an existing answer\n  \
                      - --dismiss  write a dismissal tombstone (reason optional)\n  \
                      - --clear    remove the dismissal tombstone if present, else the answer\n\
                      \n\
                      TEXT is required for every mode except --dismiss/--clear (optional reason\n\
                      there), and is forbidden with --clear. -t/--topic resolves to exactly one\n\
                      topic (ambiguous patterns are refused, listing every candidate); -i/--id\n\
                      is an exact question id."
    )]
    Answer {
        /// Answer/reason text. Required unless `--dismiss`/`--clear`;
        /// forbidden with `--clear`.
        text: Option<String>,
        /// Topic pattern; must resolve to exactly one topic.
        #[arg(short = 't', long = "topic")]
        topic: String,
        /// Exact question id (e.g. `Q-001`; unpadded forms like `Q-1`
        /// canonicalize the same way `umbod ask` mints ids) — unlike
        /// `umbod questions -i`, this is never a glob/prefix pattern.
        #[arg(short = 'i', long = "id")]
        id: String,
        /// Overwrite an existing answer entirely.
        #[arg(long, group = "answer_mode")]
        replace: bool,
        /// Append to an existing answer.
        #[arg(long, group = "answer_mode")]
        add: bool,
        /// Dismiss the question (PI tombstone).
        #[arg(long, group = "answer_mode")]
        dismiss: bool,
        /// Clear the dismissal tombstone if present, else the answer.
        #[arg(long, group = "answer_mode")]
        clear: bool,
    },

    // ----- LLM cycle -----
    /// Diff PI edits to INTENT/INBOX/QUESTIONS/STATUS across cycle snapshots.
    #[command(next_help_heading = "LLM cycle", about = "[LLM] Diff PI edits across cycles")]
    Diff {
        topic: String,
        /// Lower-bound cycle number (inclusive).
        #[arg(long)]
        from: Option<u32>,
        /// Upper-bound cycle number (inclusive).
        #[arg(long)]
        to: Option<u32>,
    },

    /// Open a new cycle (folds hard-block check + cycle-dir creation).
    #[command(next_help_heading = "LLM cycle", about = "[LLM] Begin a cycle")]
    BeginCycle {
        topic: String,
        /// Continue writing into the open cycle directory instead of starting fresh.
        #[arg(long)]
        resume: bool,
        /// Delete the open cycle directory before starting; refused for finalized cycles.
        #[arg(long)]
        abort_prior: bool,
        /// Override the commit author as "Name <email>" (default: git umbod.agent.*).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Atomic end-of-turn artifact write + STATUS update + tag.
    #[command(next_help_heading = "LLM cycle", about = "[LLM] Finish a cycle atomically")]
    FinishCycle {
        topic: String,
        /// Cycle outcome (drives FSM transition).
        #[arg(short = 'o', long, value_enum)]
        outcome: CycleOutcome,
        /// Concise next-cycle decision pointer for HANDOFF.
        #[arg(short = 'n', long)]
        next_decision: String,
        /// Comma-separated artifact paths (reports, code, etc.).
        #[arg(long, value_delimiter = ',')]
        artifacts: Vec<String>,
        /// Comma-separated `__roadmap__/` references for `dirtree-rdm`.
        #[arg(long, value_delimiter = ',')]
        roadmap_refs: Vec<String>,
        /// Required when `--outcome escalated`; free-text rationale.
        #[arg(long)]
        escalation_reason: Option<String>,
        /// Skip stamping the cycle/<topic>/NNN tag (rare).
        #[arg(long)]
        no_tag: bool,
        /// Override the commit author as "Name <email>" (default: git umbod.agent.*).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    /// Discard a partially-written cycle directory before tagging.
    #[command(next_help_heading = "LLM cycle", about = "[LLM] Discard an open cycle directory")]
    AbortCycle { topic: String },

    // ----- LLM signaling -----
    /// Ask, revise, or withdraw a question in QUESTIONS.md.
    ///
    /// Three modes, selected by flag:
    ///
    /// - **Create** (default, neither `--revise` nor `--withdraw`):
    ///   atomically appends a new question with a stable ID. Records
    ///   `*priority: soft*` by default — the cycle keeps running and the
    ///   LLM can still produce useful work around the open question.
    ///   `--hard` (or `--priority hard`) writes `*priority: hard*`
    ///   instead, which the topic-selection predicate then derives as
    ///   `blocked: N open hard question(s)` (excluded from selection)
    ///   until the PI answers — see `umbod next --explain`.
    /// - **Revise** (`--revise -i <Q-ID>`): edits the prompt and/or
    ///   priority of an existing OPEN question in place. `TEXT` (if
    ///   given) replaces the prompt; `--priority` (if given) replaces
    ///   the priority. Refused on a non-open question.
    /// - **Withdraw** (`--withdraw -i <Q-ID>`): the agent's own retraction
    ///   of an existing OPEN question (records actor `agent`, distinct
    ///   from the PI's `umbod answer --dismiss`). `TEXT` (if given) is
    ///   the withdrawal reason; omitted, it auto-fills. Refused on a
    ///   non-open question. No branch gate — agents run this mid-cycle
    ///   on `topic/<slug>`.
    ///
    /// `-t/--topic` is optional: when omitted, the topic is inferred from
    /// a `topic/<slug>` HEAD checkout (erroring clearly, never guessing,
    /// when HEAD is not on one). When given, it resolves as a pattern
    /// (exact slug, glob, or substring) via the shared topic matcher,
    /// listing every candidate on ambiguity.
    #[command(
        next_help_heading = "LLM signaling",
        about = "[LLM] Ask, revise, or withdraw a question (soft by default; --hard to block)",
        long_about = "Ask, revise, or withdraw a question in QUESTIONS.md.\n\
                      \n\
                      Three modes, selected by flag:\n\
                      \n  \
                      - Create (default, neither --revise nor --withdraw): atomically \
                      appends a new question with a stable ID. Records `*priority: soft*` \
                      by default; --hard (or --priority hard) writes `*priority: hard*`, \
                      which the topic-selection predicate then derives as `blocked: N open \
                      hard question(s)` until the PI answers — see `umbod next --explain`.\n  \
                      - Revise (--revise -i <Q-ID>): edits the prompt and/or priority of an \
                      existing OPEN question in place. Refused on a non-open question.\n  \
                      - Withdraw (--withdraw -i <Q-ID>): the agent's own retraction of an \
                      existing OPEN question (actor `agent`). TEXT is an optional reason \
                      (auto-fills when omitted). Refused on a non-open question. No branch \
                      gate — agents run this mid-cycle on `topic/<slug>`.\n\
                      \n\
                      -t/--topic is optional: omit it to infer the topic from a \
                      `topic/<slug>` HEAD checkout (errors clearly, never guesses, when HEAD \
                      is not on one). When given, it resolves as a pattern (exact slug, glob, \
                      or substring), listing every candidate on ambiguity.\n\
                      \n\
                      Legacy QUESTIONS.md files authored before the priority field \
                      existed parse as all-hard so the original blocking semantic is \
                      preserved on upgrade."
    )]
    Ask {
        /// Topic slug or pattern. Omit to infer from a `topic/<slug>`
        /// HEAD checkout.
        #[arg(short = 't', long)]
        topic: Option<String>,
        /// Target an existing question by Q-ID. Required by
        /// `--revise`/`--withdraw`; rejected when minting a new question.
        /// An exact id (unpadded forms like `Q-1` canonicalize to
        /// `Q-001`, the same as `umbod answer`) — never a glob/prefix
        /// pattern, unlike `umbod questions -i`.
        #[arg(short = 'i', long, requires = "ask_mutation_mode")]
        id: Option<String>,
        /// Question text (create mode, required), revised prompt
        /// (`--revise`, optional), or withdrawal reason (`--withdraw`,
        /// optional — auto-fills when omitted).
        #[arg(required_unless_present_any = ["revise", "withdraw"])]
        text: Option<String>,
        /// Mark the question as cycle-blocking (`*priority: hard*`).
        /// Shorthand for `--priority hard`; without it (and without
        /// `--priority`) a newly created question is recorded as soft.
        /// Invalid with `--withdraw` (mirrors `--priority`), since a
        /// withdrawal carries no priority.
        #[arg(long, conflicts_with = "priority", conflicts_with = "withdraw")]
        hard: bool,
        /// Revise the prompt and/or priority of an existing OPEN
        /// question (requires `-i`).
        #[arg(long, group = "ask_mutation_mode", requires = "id")]
        revise: bool,
        /// Withdraw (agent-side retraction of) an existing OPEN question
        /// (requires `-i`).
        #[arg(long, group = "ask_mutation_mode", requires = "id")]
        withdraw: bool,
        /// Explicit priority for create/`--revise` (`hard` or `soft`).
        /// Invalid with `--withdraw`.
        #[arg(long, value_enum, conflicts_with = "withdraw")]
        priority: Option<AskPriorityArg>,
    },

    /// Acknowledge consumed INBOX items so the CLI can clear them atomically.
    ///
    /// Each `--items` value is the lowercase 64-char SHA-256 hex digest
    /// of an INBOX entry's normalized text. ids come from `umbod show`
    /// output (the `inbox[].id` field in `--json` mode, or the
    /// `[ID <hex>...]` prefix in human mode — ASCII `"..."`, never the
    /// retired Unicode `…`).
    ///
    /// `--items` accepts either space-separated values (the
    /// LLM-friendly shape) or a single comma-separated value (the
    /// legacy shape); both forms produce the same `Vec<String>`.
    ///
    /// Examples:
    ///   umbod inbox-ack alpha --items <sha256> <sha256>
    ///   umbod inbox-ack alpha --items <sha256>,<sha256>
    #[command(
        next_help_heading = "LLM signaling",
        about = "[LLM] Acknowledge INBOX items",
        long_about = "Acknowledge consumed INBOX items so the CLI can clear them atomically.\n\
                      \n\
                      Each --items value is either the lowercase 64-char SHA-256 hex digest of \
                      an INBOX entry's normalized text, or an entry key such as `N-2`. Agents \
                      should pass the SHA id from `umbod show` (the `inbox[].id` field in --json \
                      mode, or the `[ID <hex>...]` prefix in human mode): it is refused if the \
                      entry changed since it was read. A bare `N-` key (`inbox[].key`, or the \
                      `N-003` prefix in human mode) is accepted without that check. A legacy \
                      unkeyed entry can be acked by SHA only. Any unmatched item refuses the \
                      whole ack and leaves INBOX.md untouched.\n\
                      \n\
                      --items accepts either space-separated values (the LLM-friendly shape) \
                      or a single comma-separated value (the legacy shape); both produce the \
                      same id list.\n\
                      \n\
                      Examples:\n  \
                      umbod inbox-ack alpha --items <sha256> <sha256>\n  \
                      umbod inbox-ack alpha --items <sha256>,<sha256>"
    )]
    InboxAck {
        topic: String,
        /// INBOX item ids: lowercase 64-char SHA-256 hex (guarded) or an
        /// `N-` key (unguarded). ids come from `umbod show` output. Accepts either space-separated
        /// values (`--items id1 id2 id3`) or a single comma-separated
        /// value (`--items id1,id2,id3`).
        #[arg(long, num_args = 1.., value_delimiter = ',')]
        items: Vec<String>,
        /// Override the commit author as "Name <email>" (default: git umbod.agent.*).
        #[arg(short = 'A', long)]
        author: Option<String>,
    },

    // ----- Projects (config/meta) -----
    /// List every registered project's health and how many topics need
    /// the PI — the top rung of the `list` → `status` → `show` zoom
    /// ladder.
    #[command(
        next_help_heading = "Projects",
        about = "[Shared] List registered projects and what needs you (zoom in: status, then show)"
    )]
    List,

    /// Manage the cross-project registry (`~/.config/umbod/projects.toml`).
    ///
    /// Exactly one mode applies per invocation: the default (list every
    /// registered project when `NAME` is absent, or show one project's
    /// detail when `NAME` is given), `--add PATH` (register `NAME` at
    /// `PATH`), `--remove` (drop `NAME`), `--rename NEW` (rename `NAME`
    /// to `NEW`), or `--reassign PATH` (repoint `NAME` at a new `PATH`).
    /// `--confirm` acknowledges mutating modes that need it.
    #[command(
        next_help_heading = "Projects",
        about = "[Shared] Manage the cross-project registry",
        long_about = "Manage the cross-project registry (~/.config/umbod/projects.toml).\n\
                      \n\
                      Exactly one mode applies per invocation:\n  \
                      - (default) list every registered project (NAME absent) or show one \
                      project's detail (NAME given)\n  \
                      - --add PATH       register NAME at PATH\n  \
                      - --remove         drop NAME from the registry\n  \
                      - --rename NEW     rename NAME to NEW\n  \
                      - --reassign PATH  repoint NAME at a new PATH\n\
                      \n\
                      --confirm acknowledges mutating modes that need it."
    )]
    Project {
        /// Project name. Omit to list every registered project.
        name: Option<String>,
        /// Register `name` at this path.
        #[arg(long, group = "project_mode")]
        add: Option<PathBuf>,
        /// Remove `name` from the registry.
        #[arg(long, group = "project_mode")]
        remove: bool,
        /// Rename `name` to this new name.
        #[arg(long, group = "project_mode")]
        rename: Option<String>,
        /// Repoint `name` at this new path.
        #[arg(long, group = "project_mode")]
        reassign: Option<PathBuf>,
        /// Acknowledgement gate for mutating modes that need it.
        #[arg(long)]
        confirm: bool,
    },

    /// Discover candidate umbod project roots under `PATH`.
    #[command(
        next_help_heading = "Projects",
        about = "[Shared] Discover candidate project roots"
    )]
    Discover {
        /// Root path to search under.
        path: PathBuf,
        /// Search subdirectories recursively.
        #[arg(short = 'r', long)]
        recursive: bool,
        /// Number of threads for the recursive walk (only affects
        /// `--recursive`). Defaults to `min(4, available CPUs)`; must
        /// be between 1 and 64.
        // Out-of-range values are rejected by the handler (`E_ARGUMENT`/8), not by clap's
        // own range validation (usage error, exit 2), so it agrees with
        // `docs/cli.md` §3's "numeric flag out of range" convention.
        #[arg(short = 'j', long = "jobs")]
        jobs: Option<u16>,
        /// Acknowledgement gate for any mutating follow-up.
        #[arg(long)]
        confirm: bool,
    },
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// `--json` (back-compat alias) must resolve to [`OutputMode::Json`]
    /// regardless of the `--format` default.
    #[test]
    fn output_mode_json_flag_resolves_to_json() {
        let cli = Cli::try_parse_from(["umbod", "--json", "status"]).unwrap();
        assert_eq!(cli.output_mode(), OutputMode::Json);
    }

    /// `--format json` must resolve to [`OutputMode::Json`], confirming
    /// the canonical long flag works independently of the `--json` alias.
    #[test]
    fn output_mode_format_json_resolves_to_json() {
        let cli = Cli::try_parse_from(["umbod", "--format", "json", "status"]).unwrap();
        assert_eq!(cli.output_mode(), OutputMode::Json);
    }

    /// Plain invocation (no output flags) must default to
    /// [`OutputMode::Human`].
    #[test]
    fn output_mode_default_resolves_to_human() {
        let cli = Cli::try_parse_from(["umbod", "status"]).unwrap();
        assert_eq!(cli.output_mode(), OutputMode::Human);
    }

    /// One letter must mean one long name across the whole CLI, and one
    /// long name must carry the same short (or none) on every command.
    #[test]
    fn short_flags_map_one_letter_to_one_long_name() {
        use std::collections::BTreeMap;

        fn walk(
            cmd: &clap::Command,
            path: &str,
            by_short: &mut BTreeMap<char, BTreeMap<String, Vec<String>>>,
            by_long: &mut BTreeMap<String, BTreeMap<Option<char>, Vec<String>>>,
        ) {
            for arg in cmd.get_arguments() {
                let Some(long) = arg.get_long() else { continue };
                let short = arg.get_short();
                if let Some(c) = short {
                    by_short.entry(c).or_default().entry(long.to_owned()).or_default().push(path.to_owned());
                }
                by_long.entry(long.to_owned()).or_default().entry(short).or_default().push(path.to_owned());
            }
            for sub in cmd.get_subcommands() {
                walk(sub, &format!("{path} {}", sub.get_name()), by_short, by_long);
            }
        }

        let mut cmd = <Cli as clap::CommandFactory>::command();
        // Also what makes clap's debug assert catch within-command and
        // global-vs-command collisions (see the leaf's probe record).
        cmd.build();
        let (mut by_short, mut by_long) = (BTreeMap::new(), BTreeMap::new());
        walk(&cmd, "umbod", &mut by_short, &mut by_long);

        for (c, longs) in &by_short {
            assert!(longs.len() == 1, "short -{c} maps to several long names: {longs:?}");
        }
        for (long, shorts) in &by_long {
            assert!(shorts.len() == 1, "long --{long} carries different shorts: {shorts:?}");
        }
    }
}
