//! `umbod inbox <topic> --append <text> [--re-cycle N]` —
//! append to `INBOX.md` under the shared per-topic INBOX lock.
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
//! ## Concurrency
//!
//! The actual write goes through [`crate::topics::append_inbox`], which
//! holds the exclusive sidecar lock `<topic_root>/.umbod/inbox.lock`
//! for the duration of the append. `inbox-ack` and every other INBOX.md
//! writer take the same lock, and it sits on a sidecar rather than on
//! INBOX.md because `inbox-ack` replaces INBOX.md by rename. Two
//! concurrent invocations therefore serialise: each one sees a complete
//! prior file, appends its block in full, and releases the lock — so
//! neither can interleave bytes with the other, and an append racing an
//! ack lands in the replacement file.

use std::path::Path;

use anyhow::{Context as _, Result};
use chrono::Utc;
use serde_json::json;

use crate::cli::OutputMode;
use crate::git_ops::open_repo_on_working_branch;
use crate::topics::{append_inbox_with_next_key, load_topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// Run the `umbod inbox <topic> --append <text> [--re-cycle N]`
/// command against a worktree root.
///
/// `worktree_root` is the per-topic worktree (`<project>/.umbod/
/// worktrees/<topic>/`) — same convention as the other PI signaling
/// handlers. The handler resolves the topic via [`load_topic`] to obtain a
/// [`crate::topics::Topic`] (and therefore the canonical INBOX path),
/// formats the entry as documented in the module header, and delegates
/// the write to [`append_inbox`].
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` is missing, or `topic`'s own `STATUS.md` is
///   malformed (a sibling's is never read);
/// - `topic` does not name a topic directory;
/// - [`append_inbox`] fails (lock acquisition, write, or `sync_data`).
pub fn run_inbox_append(
    topic: &str,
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

    let entry_key = append_inbox_with_next_key(resolved, |key| build_entry(key, text, re_cycle))
        .with_context(|| format!("failed to append to INBOX for topic `{topic}`"))?;

    let verb_object = format!("inbox topic {topic}");
    let details_human = match re_cycle {
        Some(n) => format!("entry appended (re: cycle-{n:03})"),
        None => "entry appended".to_owned(),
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

/// Build the INBOX entry block per the module-level format spec.
///
/// Shape: `N-NNN\n<iso-ts>\n<body>\n\n` — the key line is its own line
/// before the timestamp. The returned string is a multi-line block
/// ending with a trailing blank line so consecutive appends remain
/// visually separated. Empty `text` is collapsed to a placeholder so
/// the body line is not the bare `re: cycle-N` token (which would lie
/// about the entry's content).
fn build_entry(key: &str, text: &str, re_cycle: Option<u32>) -> String {
    let timestamp = Utc::now().to_rfc3339();
    let body = text.trim();
    let body_for_line: &str = if body.is_empty() { "(no body)" } else { body };

    let mut out = String::with_capacity(timestamp.len() + body_for_line.len() + 32);
    out.push_str(key);
    out.push('\n');
    out.push_str(&timestamp);
    out.push('\n');
    if let Some(cycle) = re_cycle {
        // Line-anchored `re: cycle-NNN <body>` so the auto-flip
        // classifier's regex matches. Numeric width is unconstrained:
        // the regex captures `\d+` so any positive integer works.
        out.push_str(&format!("re: cycle-{cycle:03} {body_for_line}\n"));
    } else {
        out.push_str(body_for_line);
        out.push('\n');
    }
    // Trailing blank line for visual separation between entries.
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_entry_emits_re_cycle_prefix_on_its_own_line() {
        let entry = build_entry("N-001", "looks good", Some(2));
        // The `re: cycle-` token must start a line so the auto-flip
        // regex `^re:\s*cycle-(\d+)` matches.
        assert!(entry.contains("\nre: cycle-002 looks good\n"));
        // Trailing blank line for separation.
        assert!(entry.ends_with("\n\n"));
        // First line is the key; second line is the timestamp.
        let mut lines = entry.lines();
        let first = lines.next().unwrap();
        assert_eq!(first, "N-001", "first line must be the entry key");
        let second = lines.next().unwrap();
        assert!(
            second.contains('T'),
            "second line should be ISO-8601 ts: {second}"
        );
    }

    #[test]
    fn build_entry_without_re_cycle_omits_prefix() {
        let entry = build_entry("N-001", "hello world", None);
        assert!(entry.contains("\nhello world\n"));
        assert!(!entry.contains("re: cycle-"));
    }

    #[test]
    fn build_entry_collapses_empty_body_to_placeholder() {
        let entry = build_entry("N-001", "   ", Some(1));
        assert!(entry.contains("\nre: cycle-001 (no body)\n"));
    }
}
