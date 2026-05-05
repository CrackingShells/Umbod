//! `wkas diff <topic> [--from N] [--to N]` — diff PI edits across cycles.
//!
//! Resolves snapshot refs via [`crate::git_ops::diff_pi_snapshot`]:
//!
//! - When both `--from` and `--to` are given, diff those two snapshot
//!   refs.
//! - When only `--from` is given, diff that snapshot against the live
//!   PI files in the worktree.
//! - When neither is given, default `--from` to the previous cycle's
//!   snapshot (`latest_cycle - 1`) so the LLM sees what the PI changed
//!   since the last finalized cycle.
//!
//! Output is a textual diff (one section per PI file that differs) for
//! the human path, or a JSON envelope listing the differing files for
//! the `--json` path.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cycles::latest_cycle;
use crate::git_ops::{diff_pi_snapshot, DiffEntry, DiffOutput};
use crate::topics::{enumerate_topics, Topic};

/// JSON output for `wkas diff`.
#[derive(Debug, Clone, Serialize)]
pub struct DiffJson {
    /// Slug of the topic being diffed.
    pub topic: String,
    /// Lower-bound cycle number (inclusive).
    pub from: u32,
    /// Upper-bound cycle number (inclusive). `None` means "current
    /// working tree".
    pub to: Option<u32>,
    /// One entry per PI file that differs.
    pub entries: Vec<DiffJsonEntry>,
}

/// JSON view of one [`DiffEntry`].
#[derive(Debug, Clone, Serialize)]
pub struct DiffJsonEntry {
    /// PI file basename (`INTENT.md`, `INBOX.md`, ...).
    pub path: String,
    /// UTF-8 lossy view of the `from` snapshot bytes. Non-UTF-8 bytes
    /// are replaced with U+FFFD; the canonical bytes still live in the
    /// snapshot ref under git.
    pub from: String,
    /// UTF-8 lossy view of the `to` snapshot or working-tree bytes.
    pub to: String,
}

/// Run the `wkas diff` command end-to-end.
///
/// `worktree_root` is the per-topic worktree (or the project root —
/// the diff API only needs a `Repository` to read snapshot refs). The
/// implementation prefers the project root because libgit2 will resolve
/// the refs from any worktree-attached `Repository::open` regardless.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `enumerate_topics` cannot find the topic (slug not present);
/// - the topic has no prior cycle to default `--from` against and the
///   caller did not pass `--from` explicitly;
/// - opening the git repository fails;
/// - [`diff_pi_snapshot`] fails (snapshot ref missing, libgit2 error).
pub fn run_diff(
    project_root: &Path,
    topic: &str,
    from: Option<u32>,
    to: Option<u32>,
    json: bool,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let resolved = find_topic(&topics, topic)?;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    let from_resolved = match from {
        Some(n) => n,
        None => {
            // Default: previous cycle's snapshot. The "previous cycle"
            // is the latest finalized cycle; subtracting one would be
            // wrong (the LLM wants the last cycle's snapshot vs current).
            let latest = latest_cycle(resolved).with_context(|| {
                format!("failed to probe cycles dir for topic `{topic}`")
            })?;
            latest.ok_or_else(|| {
                anyhow!(
                    "topic `{topic}` has no prior cycle; pass --from N explicitly"
                )
            })?
        }
    };

    let diff = diff_pi_snapshot(&repo, &resolved.slug, from_resolved, to).with_context(|| {
        let to_label = to.map_or_else(|| "current".to_owned(), |n| format!("{n:03}"));
        format!(
            "failed to diff snapshots for topic `{topic}` ({from_resolved:03} → {to_label})"
        )
    })?;

    if json {
        let envelope = DiffJson {
            topic: resolved.slug.clone(),
            from: from_resolved,
            to,
            entries: diff
                .entries
                .iter()
                .map(diff_entry_to_json)
                .collect(),
        };
        let s = serde_json::to_string_pretty(&envelope)
            .context("failed to serialize diff output as JSON")?;
        println!("{s}");
    } else {
        print_human(&resolved.slug, from_resolved, to, &diff);
    }
    Ok(())
}

/// Locate the [`Topic`] matching `slug` in `topics`.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: returns a reference into the caller-owned slice; no
    // ownership transfer needed.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}

fn diff_entry_to_json(e: &DiffEntry) -> DiffJsonEntry {
    DiffJsonEntry {
        // BORROW: file_name returns Option<&OsStr>; we materialise an
        // owned String here so the JSON envelope can outlive the
        // borrow.
        path: e
            .path
            .file_name()
            .and_then(|os| os.to_str())
            .unwrap_or("<non-utf8>")
            .to_owned(),
        from: String::from_utf8_lossy(&e.from_bytes).into_owned(),
        to: String::from_utf8_lossy(&e.to_bytes).into_owned(),
    }
}

fn print_human(slug: &str, from: u32, to: Option<u32>, diff: &DiffOutput) {
    let to_label = to.map_or_else(|| "current".to_owned(), |n| format!("cycle-{n:03}"));
    if diff.entries.is_empty() {
        println!("✓ no PI-file changes between cycle-{from:03} and {to_label} (topic `{slug}`)");
        return;
    }
    println!(
        "→ PI-file diff: topic=`{slug}` from=cycle-{from:03} to={to_label}"
    );
    for entry in &diff.entries {
        let name = entry
            .path
            .file_name()
            .and_then(|os| os.to_str())
            .unwrap_or("<non-utf8>");
        println!();
        println!("--- {name} (cycle-{from:03}) ---");
        println!(
            "{}",
            String::from_utf8_lossy(&entry.from_bytes).trim_end()
        );
        println!("+++ {name} ({to_label}) +++");
        println!(
            "{}",
            String::from_utf8_lossy(&entry.to_bytes).trim_end()
        );
    }
}
