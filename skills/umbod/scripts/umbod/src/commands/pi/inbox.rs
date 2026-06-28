//! `umbod inbox <topic> --append <text> [--re-cycle N]` —
//! `flock`-protected append to `INBOX.md`.
//!
//! ## Entry shape
//!
//! Each append produces a small block formatted as:
//!
//! ```text
//! <ISO-8601 UTC timestamp>
//! re: cycle-NNN <text>
//! <blank line>
//! ```
//!
//! …or, when `re_cycle` is `None`:
//!
//! ```text
//! <ISO-8601 UTC timestamp>
//! <text>
//! <blank line>
//! ```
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
//! `state` module's public regex (which is exercised by the existing
//! `auto_flip_classify_inbox_re_cycle` integration test).
//!
//! ## Concurrency
//!
//! The actual write goes through [`crate::topics::append_inbox`], which
//! holds an exclusive `flock` on the file for the duration of the
//! append. Two concurrent invocations therefore serialise: each one
//! sees a complete prior file, appends its block in full, and releases
//! the lock — so neither can interleave bytes with the other.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::cli::OutputMode;
use crate::git_ops::assert_head_on_working_branch;
use crate::topics::{append_inbox, enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::json::{render_summary, SummaryArgs};

/// Run the `umbod inbox <topic> --append <text> [--re-cycle N]`
/// command against a worktree root.
///
/// `worktree_root` is the per-topic worktree (`<project>/.umbod/
/// worktrees/<topic>/`) — same convention as the other PI signaling
/// handlers. The handler resolves the topic via [`enumerate_topics`]
/// to obtain a [`Topic`] (and therefore the canonical INBOX path),
/// formats the entry as documented in the module header, and delegates
/// the write to [`append_inbox`].
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing or a sibling
///   `STATUS.md` is malformed);
/// - `topic` does not match any enumerated slug;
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
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_working_branch(&repo)?;

    let topics = enumerate_topics(worktree_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            worktree_root.display()
        )
    })?;
    let resolved = find_topic(&topics, topic)?;

    let entry = build_entry(text, re_cycle);
    append_inbox(resolved, &entry)
        .with_context(|| format!("failed to append to INBOX for topic `{topic}`"))?;

    let verb_object = format!("inbox topic {topic}");
    let details_human = match re_cycle {
        Some(n) => format!("entry appended (re: cycle-{n:03})"),
        None => "entry appended".to_owned(),
    };
    let details_json = json!({
        "re_cycle": re_cycle,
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
        }),
    );
    Ok(())
}

/// Locate the [`Topic`] matching `slug` in the enumerated list.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: `topics` is borrowed from the caller; we return a
    // borrowed reference so the caller keeps ownership of the Vec.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}

/// Build the INBOX entry block per the module-level format spec.
///
/// The returned string is a multi-line block ending with a trailing
/// blank line so consecutive appends remain visually separated. Empty
/// `text` is collapsed to a single space so the resulting line is not
/// the bare `re: cycle-N` token (which would lie about the entry's
/// content).
fn build_entry(text: &str, re_cycle: Option<u32>) -> String {
    let timestamp = Utc::now().to_rfc3339();
    let body = text.trim();
    let body_for_line: &str = if body.is_empty() { "(no body)" } else { body };

    let mut out = String::with_capacity(timestamp.len() + body_for_line.len() + 32);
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
        let entry = build_entry("looks good", Some(2));
        // The `re: cycle-` token must start a line so the auto-flip
        // regex `^re:\s*cycle-(\d+)` matches.
        assert!(entry.contains("\nre: cycle-002 looks good\n"));
        // Trailing blank line for separation.
        assert!(entry.ends_with("\n\n"));
        // First line is the timestamp.
        let first = entry.lines().next().unwrap();
        assert!(first.contains('T'), "first line should be ISO-8601 ts: {first}");
    }

    #[test]
    fn build_entry_without_re_cycle_omits_prefix() {
        let entry = build_entry("hello world", None);
        assert!(entry.contains("\nhello world\n"));
        assert!(!entry.contains("re: cycle-"));
    }

    #[test]
    fn build_entry_collapses_empty_body_to_placeholder() {
        let entry = build_entry("   ", Some(1));
        assert!(entry.contains("\nre: cycle-001 (no body)\n"));
    }
}
