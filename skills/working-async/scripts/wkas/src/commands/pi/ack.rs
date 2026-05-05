//! `wkas ack <topic>` — record a PI acknowledgement marker.
//!
//! Writes (or refreshes) `<topic_root>/.wkas/ack`. The auto-flip
//! predicate in [`crate::state::classify_signal`] recognises the
//! marker as a [`crate::state::SignalClass::WkasAck`] — a
//! resolution-shaped signal that flips `needs-pi-review → active` on
//! the next `wkas wake`.
//!
//! Refusal rules (mirrors the leaf spec):
//! - `paused` and `closed` topics require explicit `wkas resume` /
//!   `wkas reopen`. Silently sending them an ack would conflict with
//!   the PI's earlier explicit pause / close intent, so this handler
//!   refuses up front rather than relying on the FSM's later edge
//!   rejection.
//!
//! The marker lives at `<topic_root>/.wkas/ack` (a *file* inside the
//! `.wkas/` directory) — not `.wkas-ack` at the topic root — because
//! that is the path [`crate::state::classify_signal`] already
//! detects. Aligning the writer with the existing detector keeps the
//! `state` public surface stable.

use std::fs;
use std::io::Write as _;
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use serde_json::json;

use crate::state::{parse_status, TopicState};
use crate::ux::json::render_summary;

/// Run the `wkas ack <topic>` command against a worktree root.
///
/// `worktree_root` is the per-topic worktree
/// (`<project>/.wkas/worktrees/<topic>/`) — same convention as the
/// other PI lifecycle handlers. The marker file is written under the
/// topic's directory `<worktree_root>/__threads__/<topic>/.wkas/ack`.
///
/// Steps:
/// 1. Read `STATUS.md` to obtain the current state.
/// 2. Refuse if the topic is `paused` or `closed`.
/// 3. Create the `.wkas/` directory under the topic root if missing.
/// 4. Open the `ack` file for create-or-truncate, write a single
///    timestamp line, and `sync_all` so the bytes hit disk before
///    the handler returns. (Truncating rather than appending keeps
///    the file size bounded across many acks; the auto-flip predicate
///    only checks for existence, so per-ack history is not load-bearing.)
/// 5. Print the confirmation line.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `STATUS.md` is missing or malformed (propagated from
///   [`parse_status`]);
/// - the topic state is `paused` or `closed`;
/// - any I/O failure during `.wkas/` create or `ack` write.
pub fn run_ack(topic: &str, worktree_root: &Path, json: bool) -> Result<()> {
    let topic_root = worktree_root.join("__threads__").join(topic);
    let status_path = topic_root.join("STATUS.md");
    let (status, _body) = parse_status(&status_path)
        .with_context(|| format!("failed to read STATUS for topic `{topic}`"))?;

    match status.state {
        // EXPLICIT: closed and paused are PI-intent states. The PI
        // ran an explicit lifecycle command to put the topic there;
        // ack would be ambiguous (does it mean "I changed my mind,
        // resume this" or "noted, keep paused"?). Force the PI to
        // disambiguate via `wkas resume` / `wkas reopen`.
        TopicState::Closed => {
            return Err(anyhow!(
                "refusing to ack topic `{topic}`: state is `closed`. \
                 Run `wkas reopen {topic} --confirm` first if you want \
                 to reactivate it."
            ));
        }
        TopicState::Paused => {
            return Err(anyhow!(
                "refusing to ack topic `{topic}`: state is `paused`. \
                 Run `wkas resume {topic}` first if you want to \
                 reactivate it."
            ));
        }
        // EXPLICIT: every other state accepts the ack. Active doesn't
        // need it, but writing the marker is harmless — the auto-flip
        // predicate only consults it from `needs-pi-review`. Stalled
        // also accepts so the PI's intent is recorded even though the
        // marker alone won't lift `stalled` (only `wkas resume` does).
        TopicState::Active
        | TopicState::NeedsPiReview
        | TopicState::Blocked
        | TopicState::Stalled => {}
    }

    let wkas_dir = topic_root.join(".wkas");
    fs::create_dir_all(&wkas_dir).with_context(|| {
        format!(
            "failed to create `.wkas/` under topic `{topic}` at `{}`",
            wkas_dir.display()
        )
    })?;
    let marker = wkas_dir.join("ack");
    write_marker(&marker)
        .with_context(|| format!("failed to write ack marker at `{}`", marker.display()))?;

    let verb_object = format!("ack topic {topic}");
    let details_human = "next wake will resume".to_owned();
    let details_json = json!({ "marker": marker.display().to_string() });
    println!(
        "{}",
        render_summary("ack", Some(topic), &verb_object, &details_human, details_json, json),
    );
    Ok(())
}

/// Write a one-line ISO-8601 UTC timestamp to `path`, creating or
/// truncating as needed and flushing to disk before returning.
fn write_marker(path: &Path) -> std::io::Result<()> {
    // The body content is informational only — the auto-flip predicate
    // checks `path.exists()`, not the file contents — so a single
    // timestamp line is sufficient for human inspection.
    let now = Utc::now().to_rfc3339();
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    f.write_all(now.as_bytes())?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    Ok(())
}
