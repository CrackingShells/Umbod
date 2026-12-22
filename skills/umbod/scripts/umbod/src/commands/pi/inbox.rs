//! `umbod inbox <topic?> [-t|--topic T] (--append|--overwrite <msg>) [-i|--id K] [--re-cycle N]` —
//! append to `INBOX.md`, or overwrite / targeted-append to an
//! already-registered entry, under the shared per-topic INBOX lock.
//!
//! ## Entry shape
//!
//! Each append produces a small block formatted as:
//!
//! ```text
//! N-NNN
//! <ISO-8601 UTC timestamp>
//! re: cycle-NNN <text>
//! <blank line>
//! ```
//!
//! …or, when `re_cycle` is `None`:
//!
//! ```text
//! N-NNN
//! <ISO-8601 UTC timestamp>
//! <text>
//! <blank line>
//! ```
//!
//! ### Why a key line first
//!
//! `N-NNN` is a one-round entry-key index (consumed with the inbox,
//! not reused after an ack). The key is minted `max+1` from the
//! `N-` keys already in this INBOX via the shared questions-style
//! helper (`format_id`/`mint_next_id`) — same zero-pad rule as
//! `Q-001`. The key line is its own line *before* the timestamp and
//! participates in the `inbox-ack` digest, so the digest covers the
//! stable identity of the entry along with its body.
//!
//! ### Why timestamp on its own line
//!
//! The auto-flip predicate in [`crate::state::classify_signal`] detects
//! the `InboxReCycle` signal class with the line-anchored regex
//! `^re:\s*cycle-(\d+)`. If the timestamp prefixed the entry on the
//! same line (`<ts> re: cycle-001 …`) the regex would not match and the
//! `re-cycle` semantic would be lost. Putting the timestamp on its own
//! line preserves both the chronological audit trail (the PI sees who
//! wrote what when) *and* the classifier's match — without touching the
//! `state` module's public regex.
//!
//! ## Write modes
//!
//! Exactly one write mode per invocation (clap's `inbox_write_mode` group):
//!
//! | Flags | Effect |
//! |-------|--------|
//! | `--append <msg>` (no `--id`) | append a new keyed entry (`N-` max+1) |
//! | `--append <msg> --id <key>` | concatenate `<msg>` onto that entry's body |
//! | `--overwrite <msg> --id <key>` | replace that entry's body (key+timestamp intact) |
//!
//! `--append`/`--overwrite` are mutually exclusive (same clap group).
//! An unknown `--id` is [`UmbodError::NotFound`] naming the key.
//!
//! ## Concurrency
//!
//! Appends go through [`crate::inbox::append_new`]; targeted edits go
//! through [`crate::inbox::edit`]. Both hold the exclusive sidecar lock
//! `<topic_root>/.umbod/inbox.lock`
//! for the duration of the write. `inbox-ack` and every other INBOX.md
//! writer take the same lock, and it sits on a sidecar rather than on
//! INBOX.md because `inbox-ack` replaces INBOX.md by rename. Two
//! concurrent invocations therefore serialise: each one sees a complete
//! prior file, mutates its entry in full, and releases the lock — so
//! neither can interleave bytes with the other, and an append racing an
//! ack lands in the replacement file.

use std::path::Path;

use anyhow::{Context as _, Result};
use serde_json::json;

use crate::cli::OutputMode;
use crate::git_ops::open_repo_on_working_branch;
use crate::inbox::{self, Edit};
use crate::matcher::canonicalize_id;
use crate::topics::load_topic;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// One resolved write action for `umbod inbox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxWrite {
    /// Append a new keyed entry (`--append`, no `--id`).
    AppendNew,
    /// Append text onto an existing entry's body (`--append` + `--id`).
    AppendTo { id: String },
    /// Replace an existing entry's body (`--overwrite` + `--id`).
    Overwrite { id: String },
}

/// Run the `umbod inbox` command against a worktree root.
///
/// `worktree_root` is the PI's main checkout / worktree — same
/// convention as the other PI signaling handlers. The handler resolves
/// the topic via [`load_topic`] to obtain a [`crate::topics::Topic`]
/// (and therefore the canonical INBOX path) and delegates the write:
///
/// - [`InboxWrite::AppendNew`] → [`inbox::append_new`] (mints the next
///   `N-` key);
/// - [`InboxWrite::AppendTo`] / [`InboxWrite::Overwrite`] →
///   [`inbox::edit`] with [`Edit::Add`] / [`Edit::Replace`]
///   (key+timestamp intact).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` is missing, or `topic`'s own `STATUS.md` is
///   malformed (a sibling's is never read);
/// - `topic` does not name a topic directory;
/// - the write fails: lock acquisition, write, `sync_data`, or
///   (for targeted modes) the `--id` key is not registered
///   (`E_NOTFOUND`).
pub fn run_inbox(
    topic: &str,
    write: InboxWrite,
    text: &str,
    re_cycle: Option<u32>,
    worktree_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // Branch-alignment gate: PI signaling lands on `main`. Run before
    // any I/O so a misplaced invocation never partially mutates state.
    open_repo_on_working_branch(worktree_root)?;

    let loaded = load_topic(worktree_root, topic).map_err(UmbodError::from)?;
    let resolved = &loaded;

    match write {
        InboxWrite::AppendNew => {
            let entry_key = inbox::append_new(resolved, text, re_cycle)
                .map_err(UmbodError::from)
                .with_context(|| format!("failed to append to INBOX for topic `{topic}`"))?;

            let verb_object = format!("inbox topic {topic}");
            let details_human = match re_cycle {
                Some(n) => format!("entry appended (re: cycle-{n:03}, {entry_key})"),
                None => format!("entry appended ({entry_key})"),
            };
            let details_json = json!({
                "re_cycle": re_cycle,
                "entry_key": entry_key,
                "path": resolved.inbox_path.display().to_string(),
            });
            println!(
                "{}",
                render_summary(SummaryArgs {
                    command: "inbox",
                    topic: Some(topic),
                    verb_object: &verb_object,
                    details_human: &details_human,
                    details_json,
                    mode,
                    color,
                    transition: None,
                    details_cap: None,
                }),
            );
            Ok(())
        }
        InboxWrite::AppendTo { id } => {
            let edit = Edit::Add { text: text.to_owned() };
            edit_targeted(resolved, topic, &id, edit, mode, color)
        }
        InboxWrite::Overwrite { id } => {
            let edit = Edit::Replace { text: text.to_owned(), re_cycle: None };
            edit_targeted(resolved, topic, &id, edit, mode, color)
        }
    }
}

fn edit_targeted(
    resolved: &crate::topics::Topic,
    topic: &str,
    id: &str,
    edit: Edit,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let edit_label = match &edit {
        Edit::Add { .. } => "append",
        Edit::Replace { .. } => "overwrite",
        Edit::Remove => "remove",
    };
    let entry_key = inbox::edit(resolved, id, edit)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to edit INBOX entry `{id}` for topic `{topic}`"))?;

    let verb_object = format!("inbox topic {topic}");
    let details_human = match edit_label {
        "overwrite" => format!("entry {entry_key} overwritten (key + timestamp intact)"),
        "remove" => format!("entry {entry_key} removed"),
        _ => format!("text appended to entry {entry_key} (key + timestamp intact)"),
    };
    let details_json = json!({
        "entry_key": entry_key,
        "edit": edit_label,
        "path": resolved.inbox_path.display().to_string(),
    });
    println!(
        "{}",
        render_summary(SummaryArgs {
            command: "inbox",
            topic: Some(topic),
            verb_object: &verb_object,
            details_human: &details_human,
            details_json,
            mode,
            color,
            transition: None,
            details_cap: None,
        }),
    );
    Ok(())
}


/// Resolve the inbox write mode that clap's `Inbox` fields express.
///
/// Returns an [`UmbodError::InvalidArgument`] when the caller supplied
/// neither `--append` nor `--overwrite`, or when `--id` is present
/// without a write flag. Clap's mutual-exclusion group already
/// rejects the "both write flags" case before this runs.
pub fn resolve_write(append: Option<&str>, overwrite: Option<&str>, id: Option<&str>) -> Result<InboxWrite> {
    match (append, overwrite, id) {
        (Some(_), Some(_), _) => Err(UmbodError::InvalidArgument(
            "inbox takes exactly one write mode: --append or --overwrite".to_owned(),
        )
        .into()),
        (None, None, _) => Err(UmbodError::InvalidArgument(
            "inbox requires exactly one write mode: --append or --overwrite".to_owned(),
        )
        .into()),
        (Some(_), None, None) => Ok(InboxWrite::AppendNew),
        (Some(_), None, Some(id)) => Ok(InboxWrite::AppendTo {
            id: canonicalize_id("N-", id),
        }),
        (None, Some(_), None) => Err(UmbodError::InvalidArgument(
            "--overwrite requires --id <key> to target an entry".to_owned(),
        )
        .into()),
        (None, Some(_), Some(id)) => Ok(InboxWrite::Overwrite {
            id: canonicalize_id("N-", id),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_write_append_new_without_id() {
        assert_eq!(
            resolve_write(Some("n"), None, None).unwrap(),
            InboxWrite::AppendNew
        );
    }

    #[test]
    fn resolve_write_append_with_id_targets_entry() {
        assert_eq!(
            resolve_write(Some("n"), None, Some("N-002")).unwrap(),
            InboxWrite::AppendTo { id: "N-002".to_owned() }
        );
    }

    #[test]
    fn resolve_write_overwrite_requires_id() {
        assert!(resolve_write(None, Some("n"), None).is_err());
        assert_eq!(
            resolve_write(None, Some("n"), Some("N-3")).unwrap(),
            InboxWrite::Overwrite { id: "N-003".to_owned() }
        );
    }

    #[test]
    fn resolve_write_both_flags_refused() {
        let err = resolve_write(Some("a"), Some("b"), Some("N-001")).unwrap_err();
        assert!(err.to_string().contains("one write mode"));
    }

    #[test]
    fn resolve_write_neither_flag_refused() {
        let err = resolve_write(None, None, Some("N-001")).unwrap_err();
        assert!(err.to_string().contains("one write mode"));
    }
}
