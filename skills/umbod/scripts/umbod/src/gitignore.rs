//! `.gitignore` helper for umbod-managed runtime-state rules.
//!
//! Manages the `.umbod/` gitignore rule that the runtime-local state
//! files under `<topic_root>/.umbod/` need: the `ack` marker (written
//! by `umbod ack`), the stall `counter` (written by
//! `state::write_stall_counter`), and the `cycle.lock` flock primitive
//! (held by `acquire_cycle_lock` / `abort_cycle`). None of those
//! files are meant to be committed; without the gitignore rule they
//! show up as untracked clutter in `git status` after PI ack.
//!
//! The helper writes umbod-owned rules inside a sentinel-bracketed
//! block so user-authored entries elsewhere in `.gitignore` are
//! preserved verbatim across re-runs and across topics.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// Opening sentinel for the umbod-managed block. Exact-line match
/// (after `.trim_end()`) is used to detect the block on re-run.
const SENTINEL_BEGIN: &str = "# >>> umbod-managed (do not edit between these markers) >>>";

/// Closing sentinel for the umbod-managed block.
const SENTINEL_END: &str = "# <<< umbod-managed <<<";

/// Ensure `<project_root>/.gitignore` carries the umbod-managed
/// `entries`, idempotently across calls and across topics.
///
/// Returns `Ok(true)` iff the file was modified, `Ok(false)` if every
/// requested entry was already present inside an existing umbod-managed
/// block (no write occurred). User-authored rules outside the
/// sentinel-bracketed block are preserved verbatim.
///
/// Behaviour:
/// - If `.gitignore` is missing, creates it containing only the
///   sentinel block + entries.
/// - If `.gitignore` exists with no umbod-managed block, appends the
///   block to the end (separated by a blank line if the file did not
///   already end with one).
/// - If the block exists, replaces it with one containing the union
///   of (existing entries inside the block) + (any new `entries` not
///   yet present), preserving order: existing first, new ones
///   appended, dedup applied.
///
/// Writes are atomic: content goes to `<project_root>/.gitignore.umbod-tmp`
/// first, is fsynced, then renamed onto `.gitignore`. This keeps a
/// crash mid-write from leaving a half-written `.gitignore`.
///
/// # Errors
///
/// Returns [`io::Error`] for:
/// - failure reading the existing `.gitignore` (other than `NotFound`,
///   which is treated as "create a fresh file");
/// - failure creating, writing, or fsyncing the temporary file;
/// - failure renaming the temporary file onto `.gitignore`.
pub fn ensure_gitignore_entries(project_root: &Path, entries: &[&str]) -> io::Result<bool> {
    let gitignore_path = project_root.join(".gitignore");

    let existing: Option<String> = match fs::read_to_string(&gitignore_path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };

    let new_content = match existing.as_deref() {
        // EXPLICIT: missing `.gitignore` — create a fresh file
        // containing only the sentinel block + entries. No prior
        // user-authored rules to preserve.
        None => render_fresh(entries),
        Some(body) => {
            let block_span = locate_block(body);
            match block_span {
                Some((start, end)) => {
                    let inside = extract_block_entries(body, start, end);
                    let merged = merge_entries(&inside, entries);
                    if merged == inside {
                        // EXPLICIT: every requested entry is already
                        // inside the block; no-op return path so
                        // re-runs across topics do not rewrite the
                        // file mtime or churn git index.
                        return Ok(false);
                    }
                    splice_block(body, start, end, &merged)
                }
                None => append_block(body, entries),
            }
        }
    };

    if existing.as_deref() == Some(new_content.as_str()) {
        return Ok(false);
    }

    write_atomic(&gitignore_path, project_root, new_content.as_bytes())?;
    Ok(true)
}

/// Render a fresh `.gitignore` containing only the sentinel block.
fn render_fresh(entries: &[&str]) -> String {
    let mut out = String::new();
    out.push_str(SENTINEL_BEGIN);
    out.push('\n');
    for e in entries {
        out.push_str(e);
        out.push('\n');
    }
    out.push_str(SENTINEL_END);
    out.push('\n');
    out
}

/// Locate the umbod-managed block in `body`. Returns the byte offsets
/// of the opening sentinel line's start and the closing sentinel
/// line's end (one past the trailing `\n`, or end-of-string), or
/// `None` if no block is present.
fn locate_block(body: &str) -> Option<(usize, usize)> {
    let mut start: Option<usize> = None;
    let mut cursor: usize = 0;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');
        if start.is_none() && trimmed == SENTINEL_BEGIN {
            start = Some(cursor);
        } else if let Some(s) = start {
            if trimmed == SENTINEL_END {
                return Some((s, cursor + line.len()));
            }
        }
        cursor += line.len();
    }
    // Handle the case where the last line lacks a trailing newline.
    if let Some(s) = start {
        // BORROW: `tail` is a short-lived `&str` slice of `body` used
        // only to test the final unterminated line against the closing
        // sentinel.
        let tail = &body[s..];
        if let Some(last_line) = tail.lines().last() {
            if last_line.trim_end_matches('\r') == SENTINEL_END {
                return Some((s, body.len()));
            }
        }
    }
    None
}

/// Extract the entry lines that live inside the sentinel block, in
/// source order. Empty lines and comment-only lines inside the block
/// are dropped — only entries are preserved (we own the block).
fn extract_block_entries(body: &str, start: usize, end: usize) -> Vec<String> {
    // INDEX: `start..end` are byte offsets returned by [`locate_block`]
    // from the same `body`; they always line up to a UTF-8 boundary
    // (sentinel lines are ASCII and `split_inclusive('\n')` preserves
    // boundaries).
    let block = &body[start..end];
    let mut out: Vec<String> = Vec::new();
    for (i, line) in block.lines().enumerate() {
        let trimmed = line.trim_end_matches('\r');
        // Skip the two sentinel lines (first and last non-empty lines
        // in the block).
        if i == 0 && trimmed == SENTINEL_BEGIN {
            continue;
        }
        if trimmed == SENTINEL_END {
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        out.push(trimmed.to_owned());
    }
    out
}

/// Merge `existing` block entries with new `incoming` entries: keep
/// existing order first, then append any incoming not already present.
/// Deduplicates on exact-line match.
fn merge_entries(existing: &[String], incoming: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = existing.to_vec();
    for e in incoming {
        let s = (*e).to_owned();
        if !out.iter().any(|x| x == &s) {
            out.push(s);
        }
    }
    out
}

/// Replace the block at `[start, end)` in `body` with a fresh block
/// containing `entries`.
fn splice_block(body: &str, start: usize, end: usize, entries: &[String]) -> String {
    // INDEX: `start..end` are the same offsets returned by
    // [`locate_block`]; safe UTF-8 boundaries.
    let mut out = String::with_capacity(body.len());
    out.push_str(&body[..start]);
    out.push_str(SENTINEL_BEGIN);
    out.push('\n');
    for e in entries {
        out.push_str(e);
        out.push('\n');
    }
    out.push_str(SENTINEL_END);
    out.push('\n');
    out.push_str(&body[end..]);
    out
}

/// Append a fresh sentinel block to `body`, separated by a blank line
/// when `body` does not already end with `\n\n`.
fn append_block(body: &str, entries: &[&str]) -> String {
    let mut out = String::with_capacity(body.len() + 64);
    out.push_str(body);
    if !body.is_empty() && !body.ends_with('\n') {
        out.push('\n');
    }
    if !body.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(SENTINEL_BEGIN);
    out.push('\n');
    for e in entries {
        out.push_str(e);
        out.push('\n');
    }
    out.push_str(SENTINEL_END);
    out.push('\n');
    out
}

/// Write `bytes` atomically to `target` by writing to
/// `<project_root>/.gitignore.umbod-tmp`, fsyncing, then renaming. The
/// rename is atomic on POSIX and on NTFS for same-volume targets,
/// which is always the case here since the temp file lives in the
/// same directory.
fn write_atomic(target: &Path, project_root: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = project_root.join(".gitignore.umbod-tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, target)?;
    Ok(())
}
