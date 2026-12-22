//! `umbod inbox -t PATTERN [TEXT] [-i KEY (--add|--replace|--remove)] [--re-cycle N]`
//! — the PI-facing INBOX write verb, in the same grammar as
//! `umbod answer` (see `pi/answer.rs`).
//!
//! Branch-alignment gate first, then resolve the topic pattern, then
//! mutate through [`crate::inbox`], then render a truthful summary. All
//! parsing, minting and file mutation lives in `src/inbox.rs`; this
//! module only maps CLI modes onto it.
//!
//! ## Modes
//!
//! | Flags                  | [`InboxMutation`]                       |
//! |------------------------|-----------------------------------------|
//! | `TEXT` (default)       | `New { text, re_cycle }`                |
//! | `--add -i K TEXT`      | `Edit { key, Edit::Add { text } }`      |
//! | `--replace -i K TEXT`  | `Edit { key, Edit::Replace { .. } }`    |
//! | `--remove -i K`        | `Edit { key, Edit::Remove }`            |
//!
//! clap enforces mode/`-i`/`--re-cycle`/`--append` compatibility. The
//! arg-shape rules clap cannot express live here and run before any
//! I/O: [`resolve_topic_and_text`] (a topic is named; the legacy
//! `--append` shape) and [`build_mutation`] (TEXT required unless
//! `--remove`, forbidden with it, never empty).
//!
//! ## Entry shape
//!
//! ```text
//! N-NNN
//! <ISO-8601 UTC timestamp>
//! [re: cycle-NNN ]<text>
//! <blank line>
//! ```
//!
//! The timestamp sits on its own line so the classifier's line-anchored
//! `^re:\s*cycle-(\d+)` ([`crate::state::classify_signal`]) still sees
//! the `InboxReCycle` signal. Keys are minted `max+1` per round.
//!
//! ## Concurrency
//!
//! [`inbox::append_new`] and [`inbox::edit`] hold the exclusive sidecar
//! lock `<topic_root>/.umbod/inbox.lock`, shared with `inbox-ack`, so
//! concurrent writers serialise on complete files.

use std::path::Path;

use anyhow::Result;
use serde_json::json;

use crate::cli::OutputMode;
use crate::git_ops::open_repo_on_working_branch;
use crate::inbox::{self, Edit};
use crate::matcher::resolve_topic_pattern_in_project;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// One resolved write for `umbod inbox`.
// EXHAUSTIVE: the closed write surface of the verb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxMutation {
    /// Append a new keyed entry (default mode).
    New {
        /// Entry text.
        text: String,
        /// Optional `re: cycle-NNN` marker.
        re_cycle: Option<u32>,
    },
    /// Edit or remove the entry `key` (`--add` / `--replace` / `--remove`).
    Edit {
        /// Entry key as given on the command line (canonicalized on use).
        key: String,
        /// The edit to apply.
        edit: Edit,
    },
}

/// Map the CLI fields onto an [`InboxMutation`], refusing bad shapes.
///
/// Pure arg-shape checks, so no I/O: `TEXT` is required unless
/// `--remove`, forbidden with `--remove`, and never empty or
/// whitespace-only. `--add` needs no flag here: clap gives `-i` exactly
/// one mode, so `-i` without `--replace`/`--remove` is `--add`.
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`] for any refusal above.
pub fn build_mutation(
    text: Option<&str>,
    id: Option<&str>,
    replace: bool,
    remove: bool,
    re_cycle: Option<u32>,
) -> Result<InboxMutation> {
    if remove && text.is_some() {
        return Err(
            UmbodError::InvalidArgument("TEXT is forbidden with --remove".to_owned()).into(),
        );
    }
    if text.is_none() && !remove {
        return Err(
            UmbodError::InvalidArgument("TEXT is required unless --remove".to_owned()).into(),
        );
    }
    if text.is_some_and(|t| t.trim().is_empty()) {
        return Err(UmbodError::InvalidArgument("TEXT must not be empty".to_owned()).into());
    }
    let text = text.unwrap_or_default().to_owned();
    // EXHAUSTIVE: `-i` requires one of the `inbox_mode` flags and each
    // of them requires `-i` (clap), so no `-i` means a new entry and a
    // `-i` comes with exactly one mode: `--remove`, `--replace`, or else
    // `--add`.
    let Some(key) = id else {
        return Ok(InboxMutation::New { text, re_cycle });
    };
    let edit = if remove {
        Edit::Remove
    } else if replace {
        Edit::Replace { text, re_cycle }
    } else {
        Edit::Add { text }
    };
    Ok(InboxMutation::Edit {
        key: key.to_owned(),
        edit,
    })
}

/// Stderr note printed when the legacy `<topic> --append TEXT` shape is
/// used.
pub const LEGACY_APPEND_NOTE: &str =
    "note: `umbod inbox <topic> --append TEXT` is the legacy form; use `umbod inbox -t <topic> TEXT`";

/// Resolve which topic and TEXT an `umbod inbox` invocation names,
/// folding the hidden legacy shape `umbod inbox <topic> --append TEXT`
/// into the `-t <topic> TEXT` one. Returns `(topic, text, legacy)`;
/// `legacy` is true when the legacy shape was used, so the caller can
/// print [`LEGACY_APPEND_NOTE`]. clap already refuses `--append` with
/// `-i` or a mode flag.
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`] when no topic is named, or
/// when `--append` is given with both `-t` and a positional (which one
/// is the text would be a guess).
pub fn resolve_topic_and_text(
    topic: Option<String>,
    text: Option<String>,
    append: Option<String>,
) -> Result<(String, Option<String>, bool)> {
    let Some(appended) = append else {
        let topic = topic
            .ok_or_else(|| UmbodError::InvalidArgument("inbox requires -t/--topic".to_owned()))?;
        return Ok((topic, text, false));
    };
    if topic.is_some() && text.is_some() {
        return Err(UmbodError::InvalidArgument(
            "inbox --append takes TEXT from --append; drop the positional".to_owned(),
        )
        .into());
    }
    let topic = topic
        .or(text)
        .ok_or_else(|| UmbodError::InvalidArgument("inbox --append requires a topic".to_owned()))?;
    Ok((topic, Some(appended), true))
}

/// Run `umbod inbox` against a project root, writing to stdout.
///
/// # Errors
///
/// See [`run_inbox_to`].
pub fn run_inbox(
    topic_pattern: &str,
    mutation: InboxMutation,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_inbox_to(
        topic_pattern,
        mutation,
        project_root,
        mode,
        color,
        &mut stdout,
    )
}

/// Same as [`run_inbox`] but writes into the supplied writer.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `HEAD` is not on the configured working branch;
/// - `__threads__/` is missing, `topic_pattern` does not resolve to
///   exactly one topic (an ambiguous pattern lists the candidates), or
///   that topic's own `STATUS.md` is malformed (see
///   [`resolve_topic_pattern_in_project`]);
/// - the key is not registered (`E_NOTFOUND`, naming the key) or the
///   write fails (lock, I/O).
pub fn run_inbox_to<W: std::io::Write>(
    topic_pattern: &str,
    mutation: InboxMutation,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    // Branch-alignment gate: PI signaling lands on the working branch.
    open_repo_on_working_branch(project_root)?;

    let resolved = resolve_topic_pattern_in_project(project_root, topic_pattern)?;

    let (verb, key, re_cycle) = match mutation {
        InboxMutation::New { text, re_cycle } => {
            let key = inbox::append_new(&resolved, &text, re_cycle).map_err(UmbodError::from)?;
            ("new", key, re_cycle)
        }
        InboxMutation::Edit { key, edit } => {
            let (verb, re_cycle) = match &edit {
                Edit::Add { .. } => ("add", None),
                Edit::Replace { re_cycle, .. } => ("replace", *re_cycle),
                Edit::Remove => ("remove", None),
            };
            // `inbox::edit` canonicalizes `N-2` to `N-002` and returns it.
            let key = inbox::edit(&resolved, &key, edit).map_err(UmbodError::from)?;
            (verb, key, re_cycle)
        }
    };

    let verb_object = format!("{verb} {key} in {}", resolved.slug);
    let details_human = match re_cycle {
        Some(n) => format!("re: cycle-{n:03}"),
        None => String::new(),
    };
    let details_json = json!({
        "key": key,
        "path": resolved.inbox_path.display().to_string(),
        "re_cycle": re_cycle,
    });
    write!(
        out,
        "{}",
        render_summary(SummaryArgs {
            command: "inbox",
            topic: Some(&resolved.slug),
            verb_object: &verb_object,
            details_human: &details_human,
            details_json,
            mode,
            color,
            transition: None,
            details_cap: None,
        }),
    )?;
    writeln!(out)?;
    Ok(())
}
