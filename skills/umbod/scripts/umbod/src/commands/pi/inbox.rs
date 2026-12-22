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
//! arg-shape rules clap cannot express (TEXT required unless `--remove`,
//! forbidden with it, never empty) live in [`build_mutation`] and run
//! before any I/O.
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
use crate::matcher::{canonicalize_id, resolve_topic_pattern_in_project};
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
/// whitespace-only. The legacy `--append` shape passes its value as
/// `text` with every other field unset.
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`] for any refusal above.
pub fn build_mutation(
    text: Option<&str>,
    id: Option<&str>,
    add: bool,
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
    // EXHAUSTIVE: `inbox_mode` is a clap `ArgGroup` of exactly these
    // three booleans and each requires `-i`, so `id` is `Some` whenever
    // one is set; none set is the default new-entry mode.
    let edit = if remove {
        Edit::Remove
    } else if replace {
        Edit::Replace { text, re_cycle }
    } else if add {
        Edit::Add { text }
    } else {
        return Ok(InboxMutation::New { text, re_cycle });
    };
    let key = id
        .ok_or_else(|| {
            UmbodError::InvalidArgument("--add/--replace/--remove require -i KEY".to_owned())
        })?
        .to_owned();
    Ok(InboxMutation::Edit { key, edit })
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
            let canonical = canonicalize_id("N-", &key);
            let key = inbox::edit(&resolved, &canonical, edit).map_err(UmbodError::from)?;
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
