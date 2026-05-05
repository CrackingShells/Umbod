//! `wkas inbox-ack <topic> --items i1,i2,...` — two-phase consumption
//! of `INBOX.md` entries with an audit trail.
//!
//! Step 2 of the cmd-llm-signaling leaf.
//!
//! ## Identifier scheme
//!
//! Each `items[i]` is the lowercase 64-char SHA-256 hex digest of an
//! `INBOX.md` entry's *normalized text*. Normalization strips leading
//! and trailing whitespace from the entry block — so a writer's
//! cosmetic `\n\n` separator does not change the digest. The LLM's
//! companion read path (a future `wkas inbox-list`-style command)
//! produces the same digests over the same entries; this handler is
//! the consumer that the LLM hands the digests back to.
//!
//! Hashing the *normalized* text (rather than just the raw block bytes)
//! tolerates harmless reflow — appenders may add trailing newlines, the
//! file may have a leading blank line, etc. — without changing the
//! identifier the LLM saw.
//!
//! Entries are split on runs of one-or-more blank lines (`\n\n+`),
//! matching the shape that [`crate::topics::append_inbox`] produces.
//! Empty / whitespace-only chunks are dropped.
//!
//! ## Cycle dir target
//!
//! Archive lives at `<topic_root>/cycles/cycle-NNN/INBOX-consumed.md`
//! where `NNN = latest_cycle(topic)`. The expected flow is *mid-cycle*:
//! `begin-cycle` has already created `cycle-NNN/`, the LLM consumes
//! INBOX entries, and this handler archives them under that cycle's
//! audit trail.
//!
//! Defensive case — no cycle on disk yet: archive into
//! `cycles/cycle-NNN/` where `NNN = next_cycle_number(topic)` (the
//! slot that the upcoming `begin-cycle` will create). The handler
//! creates the directory if missing so the archive write does not
//! depend on `begin-cycle` having run. This keeps the audit trail
//! intact even on a pre-cycle ack — at worst it occupies the
//! soon-to-be-created cycle dir; the upcoming `begin-cycle` is a no-op
//! on the consumed file.
//!
//! Multi-pass acks within one cycle append to the same file (open with
//! `create | append`); this lets the LLM consume INBOX in batches
//! across the same cycle without overwriting earlier batches' record.
//!
//! ## Concurrency
//!
//! Acquires an exclusive `flock` on `INBOX.md` for the entire ack:
//! read → verify → archive → truncate-and-rewrite → release. A
//! concurrent [`crate::topics::append_inbox`] blocks on the same
//! `flock`; once we release, the appender writes its entry to the
//! filtered INBOX (which now contains only the kept entries plus,
//! shortly, the new one). Hashes the appender produced before
//! blocking remain valid against the *new* INBOX because we never
//! touched the kept entries' bytes.

use std::collections::HashSet;
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::cycles::{cycle_dir_path, latest_cycle, next_cycle_number};
use crate::topics::{enumerate_topics, Topic};

/// JSON output schema for `wkas inbox-ack`.
///
/// Mirrors the leaf spec's summary: number of entries acked plus the
/// archive path so downstream tooling can locate the audit trail.
#[derive(Debug, Clone, Serialize)]
pub struct InboxAckOutput {
    /// Topic slug.
    pub topic: String,
    /// Number of entries successfully acked.
    pub acked: usize,
    /// Cycle number that received the archive (the cycle whose
    /// `INBOX-consumed.md` was created or appended).
    pub cycle: u32,
    /// Absolute path to `cycles/cycle-NNN/INBOX-consumed.md`.
    pub archive_path: String,
}

/// Run the `wkas inbox-ack` command end-to-end.
///
/// `project_root` is the project / worktree root; tests bypass the
/// cwd resolver in [`crate::commands::llm::inbox_ack`] and pass an
/// explicit `tempfile::tempdir()` path here.
///
/// `items` is the list of stable per-entry identifiers (lowercase
/// 64-char SHA-256 hex digests of normalized entry text). Empty
/// `items` is treated as a no-op — the handler returns success
/// without touching the filesystem.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing or a sibling
///   `STATUS.md` is malformed);
/// - `topic` does not match any enumerated slug;
/// - `INBOX.md` cannot be opened, locked, read, or rewritten;
/// - any element of `items` does not match the normalized digest of a
///   current INBOX entry — the handler refuses with a structured
///   message naming the unmatched ids and INBOX is left untouched;
/// - the archive write (`cycles/cycle-NNN/INBOX-consumed.md`) fails;
/// - JSON serialization fails when `json` is `true` (essentially
///   impossible for the closed schema).
pub fn run_inbox_ack(
    topic: &str,
    items: &[String],
    project_root: &Path,
    json: bool,
) -> Result<()> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let resolved = find_topic(&topics, topic)?;

    // Resolve the archive cycle dir BEFORE acquiring the flock so we
    // do not hold the lock across cycles dir creation. The cycle
    // number is monotone — once chosen, the directory is stable for
    // the duration of the ack.
    let (cycle_n, archive_path) = resolve_archive_target(resolved)
        .with_context(|| format!("failed to resolve archive cycle dir for topic `{topic}`"))?;

    let acked = ack_under_lock(resolved, items, &archive_path)
        .with_context(|| format!("failed to ack INBOX entries for topic `{topic}`"))?;

    let output = InboxAckOutput {
        topic: resolved.slug.clone(),
        acked,
        cycle: cycle_n,
        archive_path: archive_path.display().to_string(),
    };

    if json {
        let s = serde_json::to_string(&output)
            .context("failed to serialize inbox-ack output as JSON")?;
        println!("{s}");
    } else {
        println!(
            "✓ inbox-ack: {acked} entr{plural} archived to `{path}` (cycle-{cycle:03}).",
            acked = output.acked,
            plural = if output.acked == 1 { "y" } else { "ies" },
            path = output.archive_path,
            cycle = output.cycle,
        );
    }
    Ok(())
}

/// Compute the lowercase 64-char SHA-256 hex digest of `text`.
///
/// Public so a future LLM-facing `wkas inbox-list` (or equivalent)
/// can produce the same digests this handler verifies against.
#[must_use]
pub fn entry_digest(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let out = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in out.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Split `inbox` content into entry blocks separated by one-or-more
/// blank lines (matching the shape produced by
/// [`crate::topics::append_inbox`]). Returns the list of normalized
/// (trimmed) entry strings; empty / whitespace-only chunks are
/// dropped.
///
/// Each returned entry preserves *internal* newlines so multi-line
/// entries (e.g. timestamp + body) hash to a stable digest. Only
/// leading and trailing whitespace are stripped.
#[must_use]
pub fn split_entries(inbox: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in inbox.split_inclusive('\n') {
        // BORROW: `line` is a slice of `inbox`; we never retain it past
        // the loop iteration.
        let stripped = line.strip_suffix('\n').unwrap_or(line);
        if stripped.trim().is_empty() {
            // Blank line — close out the current entry if non-empty.
            if !current.trim().is_empty() {
                out.push(current.trim().to_owned());
            }
            current.clear();
        } else {
            current.push_str(line);
        }
    }
    // EXPLICIT: trailing chunk without a closing blank line still
    // counts as an entry (defensive against hand-edits that omit the
    // final `\n\n`).
    if !current.trim().is_empty() {
        out.push(current.trim().to_owned());
    }
    out
}

/// Find the [`Topic`] matching `slug`.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: returns a shared reference into the caller's Vec; no
    // ownership transfer.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}

/// Resolve the cycle dir that should host `INBOX-consumed.md` for
/// this ack call.
///
/// Mid-cycle (the natural case): use `latest_cycle(topic)` because
/// `begin-cycle` has already created `cycles/cycle-NNN/` for the
/// in-progress cycle.
///
/// Defensive (no cycles on disk yet): use `next_cycle_number(topic)`
/// — the slot the upcoming `begin-cycle` will create — and create
/// the directory now so the archive write succeeds.
fn resolve_archive_target(topic: &Topic) -> Result<(u32, std::path::PathBuf)> {
    let cycle_n = match latest_cycle(topic)? {
        Some(n) => n,
        None => next_cycle_number(topic)?,
    };
    let cycle_dir = cycle_dir_path(topic, cycle_n);
    fs::create_dir_all(&cycle_dir).with_context(|| {
        format!(
            "failed to create cycle dir `{}` for INBOX archive",
            cycle_dir.display()
        )
    })?;
    Ok((cycle_n, cycle_dir.join("INBOX-consumed.md")))
}

/// Core flock-protected ack: read, verify, archive, rewrite.
///
/// Returns the number of entries acked on success. INBOX is left
/// untouched on every error path (we only call `set_len(0)` after the
/// archive write succeeds).
fn ack_under_lock(topic: &Topic, items: &[String], archive_path: &Path) -> Result<usize> {
    use fs2::FileExt as _;

    // Empty `items` is a no-op short-circuit — no need to acquire the
    // lock or touch the archive file.
    if items.is_empty() {
        return Ok(0);
    }

    let inbox_path = &topic.inbox_path;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(inbox_path)
        .with_context(|| format!("failed to open INBOX `{}`", inbox_path.display()))?;
    file.lock_exclusive()
        .with_context(|| format!("failed to flock INBOX `{}`", inbox_path.display()))?;

    // Guard releases the flock on every exit path. We clone the OS
    // handle so the guard owns its own `File` while the rest of the
    // function continues using `file` mutably for I/O. `unlock` on
    // either handle releases the same advisory lock.
    let lock_handle = file
        .try_clone()
        .with_context(|| format!("failed to clone handle for `{}`", inbox_path.display()))?;
    struct LockGuard(fs::File);
    impl Drop for LockGuard {
        fn drop(&mut self) {
            // Ignore failures — already on the unwind path.
            let _ = fs2::FileExt::unlock(&self.0);
        }
    }
    let _guard = LockGuard(lock_handle);

    // Read entire current content under the lock.
    file.seek(SeekFrom::Start(0))
        .with_context(|| format!("failed to seek INBOX `{}`", inbox_path.display()))?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .with_context(|| format!("failed to read INBOX `{}`", inbox_path.display()))?;

    // Hash every current entry once.
    let entries = split_entries(&content);
    let entry_hashes: Vec<String> = entries.iter().map(|e| entry_digest(e)).collect();

    // Verify all requested items match a current entry. We refuse on
    // ANY mismatch — partial acks would leave the LLM's idea of the
    // INBOX out of sync with disk.
    let live: HashSet<&str> = entry_hashes.iter().map(String::as_str).collect();
    let mut unmatched: Vec<&str> = Vec::new();
    for item in items {
        // BORROW: `item` is a `&String`; we read its `&str` view to
        // probe the set without cloning.
        if !live.contains(item.as_str()) {
            unmatched.push(item.as_str());
        }
    }
    if !unmatched.is_empty() {
        return Err(anyhow!(
            "{count} INBOX item id(s) did not match any current entry: {ids}; \
             INBOX left untouched. Re-read INBOX to obtain fresh ids.",
            count = unmatched.len(),
            ids = unmatched.join(", "),
        ));
    }

    // Partition entries into kept / archived in original order.
    let acked_set: HashSet<&str> = items.iter().map(String::as_str).collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut archived: Vec<&str> = Vec::new();
    for (entry, hash) in entries.iter().zip(entry_hashes.iter()) {
        // BORROW: both vecs hold shared slices into the local `entries`
        // / `entry_hashes` vectors which outlive this scope.
        if acked_set.contains(hash.as_str()) {
            archived.push(entry.as_str());
        } else {
            kept.push(entry.as_str());
        }
    }

    // Write the archive FIRST so a partial failure leaves INBOX intact
    // (and re-running the ack will produce the same archive bytes —
    // multi-pass appends are idempotent under the digest scheme).
    append_archive(archive_path, &archived)
        .with_context(|| format!("failed to write archive `{}`", archive_path.display()))?;

    // Rewrite INBOX in-place under the same flock. Truncate +
    // seek-to-zero + write keeps the inode stable so concurrent
    // appenders blocked on `flock` find the same file when they
    // wake.
    let new_content = render_inbox(&kept);
    file.set_len(0)
        .with_context(|| format!("failed to truncate INBOX `{}`", inbox_path.display()))?;
    file.seek(SeekFrom::Start(0))
        .with_context(|| format!("failed to rewind INBOX `{}`", inbox_path.display()))?;
    file.write_all(new_content.as_bytes())
        .with_context(|| format!("failed to write INBOX `{}`", inbox_path.display()))?;
    file.sync_data()
        .with_context(|| format!("failed to sync INBOX `{}`", inbox_path.display()))?;
    Ok(archived.len())
}

/// Render the kept entries into the on-disk INBOX shape: each entry
/// followed by a single blank line, matching
/// [`crate::topics::append_inbox`]'s shape so future hashes line up.
fn render_inbox(kept: &[&str]) -> String {
    let mut out = String::new();
    for entry in kept {
        out.push_str(entry);
        // Two newlines: one to close the entry, one for the blank
        // separator. Mirrors the trailing `\n\n` that `append_inbox`
        // emits per block.
        out.push_str("\n\n");
    }
    out
}

/// Append the archived entries to `INBOX-consumed.md` (creating the
/// file if missing). Each entry is followed by a blank line so
/// successive multi-pass acks within one cycle produce a readable
/// audit trail.
fn append_archive(path: &Path, archived: &[&str]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create archive parent dir `{}`",
                    parent.display()
                )
            })?;
        }
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("failed to open archive `{}`", path.display()))?;
    for entry in archived {
        f.write_all(entry.as_bytes())
            .with_context(|| format!("failed to write archive entry to `{}`", path.display()))?;
        f.write_all(b"\n\n")
            .with_context(|| format!("failed to write archive separator to `{}`", path.display()))?;
    }
    f.sync_data()
        .with_context(|| format!("failed to sync archive `{}`", path.display()))?;
    Ok(())
}
