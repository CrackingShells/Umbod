//! The INBOX model: the one parser, renderer, digest, key mint and
//! mutation surface for `INBOX.md` (folder-spec §7).
//!
//! ## Format
//!
//! `INBOX.md` is a sequence of *blocks* separated by runs of blank lines
//! (a whitespace-only line is blank). Leading Markdown heading lines
//! (`# Inbox`) form the file's `prefix`, even when glued to the first
//! block. A block is *keyed* when its first line is `N-<digits>` and its
//! second line parses as RFC 3339; the remaining lines are its body. Any
//! other block is *unkeyed* (a legacy entry written before keys existed):
//! it stays readable and ackable by digest, but no key can target it.
//!
//! ## Who uses it
//!
//! - `umbod inbox` appends and edits through [`append_new`] / [`edit`].
//! - `umbod show` and `umbod inbox-ack` read through [`parse`] and match
//!   on [`Entry::digest`], so the ids `show` prints and the ids `ack`
//!   accepts come from one parse and cannot drift.
//!
//! ## Concurrency
//!
//! Every writer (including `inbox-ack`) holds [`lock_inbox`] for its whole
//! read-modify-write. The lock is a sidecar file, not INBOX.md itself:
//! INBOX.md is replaced by rename, and a writer blocked on the flock of
//! the old inode would wake up holding an unlinked file and lose its entry.

use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use chrono::Utc;
use sha2::{Digest as _, Sha256};

use crate::topics::Topic;

/// Key prefix of INBOX entries (`N-001`).
const KEY_PREFIX: &str = "N-";

/// Body placeholder for an entry created with empty text, so the body line
/// is never the bare `re: cycle-N` token.
const EMPTY_BODY: &str = "(no body)";

/// File name of the INBOX sidecar lock under `<topic_root>/.umbod/`.
const INBOX_LOCK_FILE: &str = "inbox.lock";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure modes for the INBOX surface.
// EXHAUSTIVE: every external failure path is enumerated below; mapped to
// `UmbodError` in `ux/error.rs`.
#[derive(Debug, thiserror::Error)]
pub enum InboxError {
    /// An edit cited an entry key that no keyed entry carries. Same
    /// shape and wording as `QuestionsError::QuestionNotFound`.
    #[error("INBOX entry `{key}` not found in {path}")]
    KeyNotFound {
        /// Display path of the INBOX.md that was searched.
        path: String,
        /// The key as reported (canonical padded form when it parsed).
        key: String,
    },
    /// I/O failure reading, locking or writing an INBOX file.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}

/// Result alias for fallible operations in this module.
pub type InboxResult<T> = std::result::Result<T, InboxError>;

fn io_err(path: &Path, source: std::io::Error) -> InboxError {
    InboxError::Io {
        path: path.display().to_string(),
        source,
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// One INBOX block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Canonical key (`N-001`) of a keyed entry; `None` for a legacy
    /// unkeyed block.
    pub key: Option<String>,
    /// The timestamp line of a keyed entry, verbatim; `None` when unkeyed.
    pub timestamp: Option<String>,
    /// Body text: the lines after the key and timestamp of a keyed entry,
    /// or the whole block of an unkeyed one.
    pub body: String,
    /// The trimmed block text, exactly as read.
    pub block: String,
    /// [`digest`] of `block`.
    pub digest: String,
}

/// A parsed `INBOX.md`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    /// Leading heading lines (`# Inbox`), without a trailing newline;
    /// empty when the file has none.
    pub prefix: String,
    /// Blocks in file order.
    pub entries: Vec<Entry>,
}

/// Lowercase 64-char SHA-256 hex digest of `text`.
///
/// Callers pass an entry's trimmed block ([`Entry::block`]); that is the
/// id `umbod show` prints and `umbod inbox-ack` verifies.
#[must_use]
pub fn digest(text: &str) -> String {
    let out = Sha256::digest(text.as_bytes());
    let mut s = String::with_capacity(64);
    for b in out.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Trim `text` and drop blank lines inside it, so an umbod-written entry
/// is always exactly one block.
#[must_use]
pub fn normalize_text(text: &str) -> String {
    text.trim()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `true` for a Markdown heading line (`#`..`######` then a space).
fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

/// Rank of a keyed block: first line `N-<digits>`, second line RFC 3339.
fn header_rank(first: &str, second: &str) -> Option<u32> {
    chrono::DateTime::parse_from_rfc3339(second.trim()).ok()?;
    let digits = first.trim().strip_prefix(KEY_PREFIX)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn make_entry(raw_block: &str) -> Entry {
    let block = raw_block.trim().to_owned();
    let mut lines = block.lines();
    let first = lines.next().unwrap_or("");
    let second = lines.next().unwrap_or("");
    let digest = digest(&block);
    match header_rank(first, second) {
        Some(rank) => Entry {
            key: Some(crate::questions::format_id(KEY_PREFIX, rank)),
            timestamp: Some(second.to_owned()),
            body: lines.collect::<Vec<_>>().join("\n"),
            block,
            digest,
        },
        None => Entry {
            key: None,
            timestamp: None,
            body: block.clone(),
            block,
            digest,
        },
    }
}

/// Split `text` into raw blocks on runs of blank lines.
fn split_blocks(text: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in text.split_inclusive('\n') {
        let stripped = line.strip_suffix('\n').unwrap_or(line);
        let stripped = stripped.strip_suffix('\r').unwrap_or(stripped);
        if stripped.trim().is_empty() {
            if !current.trim().is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
            current.clear();
        } else {
            current.push_str(line);
        }
    }
    if !current.trim().is_empty() {
        blocks.push(current);
    }
    blocks
}

/// Parse `text` into its heading prefix and blank-line-separated blocks.
///
/// Only the first block can contribute a prefix: its leading heading
/// lines are peeled off when what remains is empty (a heading-only block)
/// or starts with a keyed header (every `init`-written INBOX has that
/// glued shape). Otherwise the whole first block is a legacy entry, kept
/// verbatim so its digest does not change.
#[must_use]
pub fn parse(text: &str) -> Inbox {
    let mut blocks = split_blocks(text);
    let mut prefix = String::new();

    if let Some(first) = blocks.first() {
        let lines: Vec<&str> = first.split_inclusive('\n').collect();
        let headings = lines
            .iter()
            .take_while(|l| is_heading(l.trim_end_matches(['\n', '\r'])))
            .count();
        if headings > 0 {
            let rest = lines[headings..].concat();
            let mut rest_lines = rest.trim().lines();
            let keyed = header_rank(
                rest_lines.next().unwrap_or(""),
                rest_lines.next().unwrap_or(""),
            )
            .is_some();
            if rest.trim().is_empty() || keyed {
                prefix = lines[..headings]
                    .iter()
                    .map(|l| l.trim_end())
                    .collect::<Vec<_>>()
                    .join("\n");
                if rest.trim().is_empty() {
                    blocks.remove(0);
                } else {
                    blocks[0] = rest;
                }
            }
        }
    }
    Inbox {
        prefix,
        entries: blocks.iter().map(|b| make_entry(b)).collect(),
    }
}

/// Render `inbox`: the prefix (if any) and one blank line, then each
/// entry's block followed by a blank line. The one renderer.
#[must_use]
pub fn render(inbox: &Inbox) -> String {
    let mut out = String::new();
    if !inbox.prefix.is_empty() {
        out.push_str(&inbox.prefix);
        out.push_str("\n\n");
    }
    for entry in &inbox.entries {
        out.push_str(&entry.block);
        out.push_str("\n\n");
    }
    out
}

/// Mint the next `N-` key: `max + 1` over the keyed entries, `N-001` when
/// there are none. A body line shaped like `N-7` never counts.
#[must_use]
pub fn next_key(inbox: &Inbox) -> String {
    let ranks = inbox.entries.iter().filter_map(|e| {
        e.key
            .as_deref()
            .and_then(|k| k.strip_prefix(KEY_PREFIX))
            .and_then(|d| d.parse::<u32>().ok())
    });
    crate::questions::mint_next_id(KEY_PREFIX, ranks)
}

// ---------------------------------------------------------------------------
// Lock
// ---------------------------------------------------------------------------

/// RAII guard for the per-topic INBOX lock. Dropping it releases the
/// advisory lock; the lock file itself is never removed (a stable inode
/// is the whole point).
#[derive(Debug)]
pub(crate) struct InboxLock(fs::File);

impl Drop for InboxLock {
    fn drop(&mut self) {
        // Ignore failure: we may already be on the unwind path, and the
        // OS releases the lock when the handle closes anyway.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

/// Block until this process holds the exclusive INBOX lock for `topic`.
///
/// The lock lives on a sidecar file, `<topic.root>/.umbod/inbox.lock`
/// (`.umbod/` is gitignored by `umbod init`), NOT on INBOX.md itself: see
/// the module docs. Every INBOX.md writer takes this one lock for the
/// whole read-modify-write.
///
/// # Errors
///
/// Returns [`InboxError::Io`] if `.umbod/` cannot be created or the lock
/// file cannot be opened or locked.
pub(crate) fn lock_inbox(topic: &Topic) -> InboxResult<InboxLock> {
    use fs2::FileExt as _;

    let dir = topic.root.join(".umbod");
    fs::create_dir_all(&dir).map_err(|source| io_err(&dir, source))?;
    let path = dir.join(INBOX_LOCK_FILE);
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| io_err(&path, source))?;
    file.lock_exclusive()
        .map_err(|source| io_err(&path, source))?;
    Ok(InboxLock(file))
}

// ---------------------------------------------------------------------------
// Mutations
// ---------------------------------------------------------------------------

/// One edit of a keyed entry.
// EXHAUSTIVE: the closed edit surface of `umbod inbox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Append `text` to the entry's body as new line(s).
    Add {
        /// Text to add (blank lines inside are dropped).
        text: String,
    },
    /// Replace the entry's whole body. Without `re_cycle` the old `re:`
    /// line goes with the rest of the body.
    Replace {
        /// New body text (blank lines inside are dropped).
        text: String,
        /// Re-attach a `re: cycle-NNN` marker to the new body.
        re_cycle: Option<u32>,
    },
    /// Drop the entry.
    Remove,
}

/// Compose a body line: `[re: cycle-NNN ]text`.
fn compose_body(text: &str, re_cycle: Option<u32>) -> String {
    match re_cycle {
        // Line-anchored `re: cycle-NNN <text>` so the auto-flip
        // classifier's regex `^re:\s*cycle-(\d+)` matches. The width is
        // unconstrained: the regex captures `\d+`.
        Some(cycle) => format!("re: cycle-{cycle:03} {text}"),
        None => text.to_owned(),
    }
}

/// `KEY\nTIMESTAMP[\nBODY]`.
fn keyed_block(key: &str, timestamp: &str, body: &str) -> String {
    if body.is_empty() {
        format!("{key}\n{timestamp}")
    } else {
        format!("{key}\n{timestamp}\n{body}")
    }
}

/// Append a new keyed entry to `topic`'s INBOX.md and return its key.
///
/// Under [`lock_inbox`]: read, [`parse`], mint [`next_key`], then write
/// `KEY\n<now rfc3339>\n[re: cycle-NNN ]<text>` at end of file in place.
/// Existing content is first closed with a blank line, so the new block is
/// never glued to the heading or the previous entry. Empty `text` becomes
/// `(no body)`.
///
/// # Errors
///
/// Returns [`InboxError::Io`] for any lock/open/read/write failure.
pub fn append_new(topic: &Topic, text: &str, re_cycle: Option<u32>) -> InboxResult<String> {
    let path = &topic.inbox_path;
    let _lock = lock_inbox(topic)?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|source| io_err(path, source))?;
    let mut existing = String::new();
    file.read_to_string(&mut existing)
        .map_err(|source| io_err(path, source))?;

    let key = next_key(&parse(&existing));
    let text = normalize_text(text);
    let text = if text.is_empty() { EMPTY_BODY } else { &text };
    let block = keyed_block(
        &key,
        &Utc::now().to_rfc3339(),
        &compose_body(text, re_cycle),
    );

    let separator = if existing.is_empty() || existing.ends_with("\n\n") {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    file.seek(SeekFrom::End(0))
        .map_err(|source| io_err(path, source))?;
    file.write_all(format!("{separator}{block}\n\n").as_bytes())
        .map_err(|source| io_err(path, source))?;
    file.sync_data().map_err(|source| io_err(path, source))?;
    Ok(key)
}

/// Apply `edit` to the keyed entry `key` of `topic`'s INBOX.md and return
/// the canonical key that was edited.
///
/// Under [`lock_inbox`]: read, [`parse`], find the entry (`N-1` finds
/// `N-001`), edit it, [`render`], then replace INBOX.md atomically. Key and
/// timestamp never change, and every other block (and the heading prefix)
/// is rendered byte-for-byte as read.
///
/// # Errors
///
/// Returns [`InboxError::KeyNotFound`] when no keyed entry carries `key`
/// (an unkeyed legacy block can never be targeted), or [`InboxError::Io`]
/// for any lock/read/write failure.
pub fn edit(topic: &Topic, key: &str, edit: Edit) -> InboxResult<String> {
    let path = &topic.inbox_path;
    let _lock = lock_inbox(topic)?;
    let existing = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(io_err(path, source)),
    };

    let canonical = crate::matcher::canonicalize_id(KEY_PREFIX, key);
    let mut inbox = parse(&existing);
    let Some(idx) = inbox
        .entries
        .iter()
        .position(|e| e.key.as_deref() == Some(canonical.as_str()))
    else {
        return Err(InboxError::KeyNotFound {
            path: path.display().to_string(),
            key: canonical,
        });
    };

    match edit {
        Edit::Remove => {
            inbox.entries.remove(idx);
        }
        Edit::Add { text } => {
            let target = &mut inbox.entries[idx];
            let added = normalize_text(&text);
            let body = match (target.body.is_empty(), added.is_empty()) {
                (_, true) => target.body.clone(),
                (true, false) => added,
                (false, false) => format!("{}\n{added}", target.body),
            };
            rebuild(target, &canonical, &body);
        }
        Edit::Replace { text, re_cycle } => {
            let body = compose_body(&normalize_text(&text), re_cycle);
            rebuild(&mut inbox.entries[idx], &canonical, &body);
        }
    }

    crate::fs_util::write_atomic(path, render(&inbox).as_bytes())
        .map_err(|source| io_err(path, source))?;
    Ok(canonical)
}

/// Re-freeze a keyed entry around a new body; key and timestamp stay.
fn rebuild(entry: &mut Entry, key: &str, body: &str) {
    let timestamp = entry.timestamp.clone().unwrap_or_default();
    entry.block = keyed_block(key, &timestamp, body);
    entry.body = body.to_owned();
    entry.digest = digest(&entry.block);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TS1: &str = "2026-12-19T00:00:00+00:00";
    const TS2: &str = "2026-12-19T06:00:00+00:00";

    fn topic_in(root: &Path) -> Topic {
        use crate::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
        Topic {
            slug: "alpha".to_owned(),
            status: StatusFrontmatter {
                topic: "alpha".to_owned(),
                state: TopicState::Active,
                priority: Priority::Normal,
                review_cadence: ReviewCadence::PerCycle,
                stall_threshold: 3,
                escalation_reason: None,
                proposed_resolution: false,
            },
            intent_path: root.join("INTENT.md"),
            inbox_path: root.join("INBOX.md"),
            questions_path: root.join("QUESTIONS.md"),
            status_path: root.join("STATUS.md"),
            cycles_dir: root.join("cycles"),
            root: root.to_path_buf(),
        }
    }

    /// G1, the cornerstone: one parse, and an edit or a removal of one
    /// keyed entry (`N-001`) leaves the heading prefix and every other
    /// block (keyed or legacy unkeyed) byte-identical. The expected
    /// neighbours are literal block texts, so the oracle does not share
    /// the parser under test.
    #[test]
    fn inbox_edit_or_remove_leaves_other_blocks_and_prefix_identical() {
        let two = format!("N-002\n{TS2}\ntwo");
        let n7 = format!("N-002\n{TS2}\nN-7");
        // (label, file text, heading prefix, untouched blocks, next key)
        let rows = [
            (
                "heading glued to the first block",
                format!("# Inbox\nN-001\n{TS1}\none\n\n{two}\n\n"),
                "# Inbox",
                vec![two.clone()],
                "N-003",
            ),
            (
                "legacy unkeyed block after a keyed one",
                format!("# Inbox\n\nN-001\n{TS1}\none\n\ntyped by hand\n\n{two}\n"),
                "# Inbox",
                vec!["typed by hand".to_owned(), two.clone()],
                "N-003",
            ),
            (
                "keyed block with a re: line",
                format!("N-001\n{TS1}\nre: cycle-002 fix it\n\n{two}\n\n"),
                "",
                vec![two.clone()],
                "N-003",
            ),
            (
                "body line shaped like N-7",
                format!("N-001\n{TS1}\none\n\n{n7}\n\n"),
                "",
                vec![n7.clone()],
                "N-003",
            ),
            (
                "several blank lines between blocks",
                format!("# Inbox\n\n\nN-001\n{TS1}\none\n \n\n\n{two}\n\n\n"),
                "# Inbox",
                vec![two.clone()],
                "N-003",
            ),
            (
                "legacy note that starts with a # line",
                format!("# my todo\nsecond line of legacy\n\nN-001\n{TS1}\none\n\n"),
                "",
                vec!["# my todo\nsecond line of legacy".to_owned()],
                "N-002",
            ),
            (
                "second heading after a heading-only block",
                format!("# Inbox\n\n# note to self\nbuy milk\n\nN-001\n{TS1}\none\n\n"),
                "# Inbox",
                vec!["# note to self\nbuy milk".to_owned()],
                "N-002",
            ),
            (
                "no trailing newline",
                format!("# Inbox\nN-001\n{TS1}\none\n\n{two}"),
                "# Inbox",
                vec![two.clone()],
                "N-003",
            ),
        ];

        // Appending must close the existing content with a blank line.
        let check_append = |label: &str, text: &str| {
            let dir = tempfile::tempdir().expect("tempdir");
            let topic = topic_in(dir.path());
            fs::write(&topic.inbox_path, text).expect("seed");
            let before = parse(text);
            let key = append_new(&topic, "appended", None).expect("append");
            assert_eq!(key, next_key(&before), "{label}: minted key");
            let after = parse(&fs::read_to_string(&topic.inbox_path).expect("read"));
            assert_eq!(after.prefix, before.prefix, "{label}: append prefix");
            let n = before.entries.len();
            assert_eq!(after.entries.len(), n + 1, "{label}: one new block");
            for (a, b) in after.entries.iter().zip(&before.entries) {
                assert_eq!(a.digest, b.digest, "{label}: append changed a block");
            }
            let new = &after.entries[n];
            assert_eq!(new.key.as_deref(), Some(key.as_str()), "{label}: new key");
            assert_eq!(new.body, "appended", "{label}: new body");
        };
        check_append("heading only, no newline", "# Inbox");

        for (label, text, prefix, untouched, next) in rows {
            assert_eq!(next_key(&parse(&text)), next, "{label}: mint");
            check_append(label, &text);
            let expected: Vec<String> = untouched.iter().map(|b| digest(b)).collect();

            let dir = tempfile::tempdir().expect("tempdir");
            let topic = topic_in(dir.path());
            let ops = [
                Edit::Add {
                    text: "added".to_owned(),
                },
                Edit::Remove,
            ];
            for (step, op) in ops.into_iter().enumerate() {
                fs::write(&topic.inbox_path, &text).expect("seed");
                edit(&topic, "N-1", op).unwrap_or_else(|e| panic!("{label}: {e}"));
                let after = parse(&fs::read_to_string(&topic.inbox_path).expect("read"));
                assert_eq!(after.prefix, prefix, "{label} step {step}: prefix");
                let kept: Vec<String> = after
                    .entries
                    .iter()
                    .filter(|e| e.key.as_deref() != Some("N-001"))
                    .map(|e| e.digest.clone())
                    .collect();
                assert_eq!(kept, expected, "{label} step {step}: other blocks changed");
            }
        }
    }
}
