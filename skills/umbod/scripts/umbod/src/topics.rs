//! Topic enumeration, ranking, and selection for `umbod next` and `umbod status`.
//!
//! A *topic* is an umbod unit of work persisted as a directory
//! `<project_root>/__threads__/<slug>/`. The four PI-owned files
//! (`STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md`) live at the top
//! of each topic dir; cycle artefacts live under `cycles/cycle-NNN/`.
//!
//! This module exposes:
//! - [`Topic`] — typed descriptor of one topic on disk.
//! - [`enumerate_topics`] — depth-1 walk of `__threads__/*/` returning every
//!   topic with parsed [`crate::state::StatusFrontmatter`]. Strict: one
//!   unparsable `STATUS.md` fails the whole walk.
//! - [`enumerate_topics_lenient`] — the same walk, but a topic whose
//!   `STATUS.md` cannot be read is reported as a [`BrokenTopic`] instead
//!   of aborting the walk.
//! - [`load_topic`] — resolve ONE slug and parse only that topic's
//!   `STATUS.md`, so a broken sibling cannot affect a command that names
//!   a different topic.
//! - [`read_intent`] / [`read_inbox`] — plain-text reads.
//! - [`lock_inbox`] — the one per-topic advisory lock every INBOX.md
//!   writer takes (a sidecar file, so it survives INBOX.md being
//!   replaced by rename).
//! - [`append_inbox`] — append under [`lock_inbox`] (R01 §"INBOX
//!   semantics" — every mutator under a per-topic advisory lock).
//! - [`clear_inbox`] — read-and-clear under [`lock_inbox`], optionally
//!   archiving the old contents to a path under the cycle directory;
//!   INBOX.md is replaced by rename, never truncated in place.
//! - [`select_next_topic`] — pure ranking function for `umbod next` (Step 3).
//!
//! `_errands/` is treated as a normal topic per the design plan: nothing in
//! this module special-cases it.

use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::state::{self, Priority, StatusError, StatusFrontmatter};

/// Directory name of the topics root under a project root:
/// `<project_root>/__threads__/`.
///
/// Single source of truth for the literal — referenced by
/// [`enumerate_topics`]'s root-presence gate and by
/// [`is_umbod_project`]. New code must reference this const rather than
/// repeating the bare string.
pub const THREADS_DIR: &str = "__threads__";

/// Cheap, non-strict predicate: does `dir` look like an umbod project root?
///
/// Checks only that `<dir>/__threads__/` exists as a directory. Deliberately
/// does **not** delegate to [`enumerate_topics`], which is strict (any one
/// topic with a malformed `STATUS.md` fails the whole call) and therefore
/// unsuitable as a discovery-time gate — `umbod discover` must not choke on
/// a project that merely has one bad topic.
#[must_use]
pub(crate) fn is_umbod_project(dir: &Path) -> bool {
    dir.join(THREADS_DIR).is_dir()
}

// ---------------------------------------------------------------------------
// Topic descriptor
// ---------------------------------------------------------------------------

/// Filesystem layout of a single topic directory under `__threads__/`.
///
/// Constructed by [`enumerate_topics`]. The `status` field is parsed from
/// `STATUS.md` at enumeration time — callers that mutate STATUS must
/// re-enumerate (or call [`crate::state::parse_status`] directly) to see
/// the updated frontmatter.
///
/// Path fields are precomputed for ergonomic call sites; they are simple
/// joins on `root` and could be derived on demand without changing
/// semantics. They are not lazily computed so `Topic` stays trivially
/// cloneable for the ranking pipeline in [`select_next_topic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topic {
    /// Directory name of the topic — equals `STATUS.md`'s `topic` field
    /// per [`StatusFrontmatter::validate`].
    pub slug: String,
    /// Parsed STATUS frontmatter at enumeration time.
    pub status: StatusFrontmatter,
    /// `<root>/INTENT.md`.
    pub intent_path: PathBuf,
    /// `<root>/INBOX.md`.
    pub inbox_path: PathBuf,
    /// `<root>/QUESTIONS.md`.
    pub questions_path: PathBuf,
    /// `<root>/STATUS.md`.
    pub status_path: PathBuf,
    /// `<root>/cycles/`. May or may not exist on disk; first-cycle topics
    /// have no `cycles/` directory yet (load-bearing for the
    /// [`select_next_topic`] tiebreak).
    pub cycles_dir: PathBuf,
    /// `<project_root>/__threads__/<slug>/`.
    pub root: PathBuf,
}

impl Topic {
    /// Return `true` iff `cycles_dir` either does not exist or contains no
    /// `cycle-NNN/` subdirectory. Used by [`select_next_topic`] to give
    /// fresh topics a tiebreak bump within their priority tier.
    #[must_use]
    pub fn is_first_cycle(&self) -> bool {
        cycles_dir_is_empty(&self.cycles_dir)
    }
}

/// `true` iff `cycles_dir` either does not exist or contains no
/// `cycle-NNN/` entry. Shared by [`Topic::is_first_cycle`] and
/// [`BrokenTopic::is_first_cycle`] so both read the directory the same
/// way.
fn cycles_dir_is_empty(cycles_dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(cycles_dir) else {
        return true;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        // BORROW: `name` is an `OsString`; we only read it to test the
        // `cycle-` prefix and never store the borrow.
        let Some(s) = name.to_str() else { continue };
        if s.starts_with("cycle-") {
            return false;
        }
    }
    true
}

/// A topic directory whose `STATUS.md` could not be read, parsed or
/// validated. Reported by [`enumerate_topics_lenient`] instead of
/// aborting the walk.
#[derive(Debug)]
pub struct BrokenTopic {
    /// Directory name under `__threads__/`.
    pub slug: String,
    /// `<root>/STATUS.md` — the file that failed.
    pub status_path: PathBuf,
    /// The parser's diagnostic, verbatim (`StatusError`'s `Display`).
    pub error: String,
    /// The typed failure, kept so a caller that must fail on this topic
    /// reports the same exit category the strict walk always did.
    cause: StatusError,
}

impl BrokenTopic {
    /// The typed failure as the [`TopicsError`] the strict walk returns
    /// for this topic. Consumes `self`.
    #[must_use]
    pub fn into_error(self) -> TopicsError {
        TopicsError::StatusParse(self.cause)
    }

    /// Same predicate as [`Topic::is_first_cycle`], read from this
    /// topic's `cycles/` directory (a sibling of its `STATUS.md`).
    #[must_use]
    pub fn is_first_cycle(&self) -> bool {
        let cycles_dir = self
            .status_path
            .parent()
            .map_or_else(|| PathBuf::from("cycles"), |root| root.join("cycles"));
        cycles_dir_is_empty(&cycles_dir)
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure modes for the I/O surface in this module.
// EXHAUSTIVE: every external failure path is enumerated below.
// `StatusParse` wraps the dedicated [`StatusError`] taxonomy verbatim so
// callers can match on it through this enum without losing fidelity.
#[derive(Debug, thiserror::Error)]
pub enum TopicsError {
    /// I/O failure reading or writing a topic file.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// `__threads__/` is absent under `project_root`.
    #[error("__threads__/ not found under {project_root}")]
    ThreadsRootMissing {
        /// Display path of the project root that lacked `__threads__/`.
        project_root: String,
    },
    /// Parsing or validating a STATUS.md failed during enumeration.
    #[error(transparent)]
    StatusParse(#[from] StatusError),
    /// [`load_topic`] found no topic directory named `slug` under
    /// `__threads__/` (including a slug that is not a single path
    /// component, which can never name one).
    #[error("topic `{slug}` not found under __threads__/")]
    TopicNotFound {
        /// The slug that was asked for, verbatim.
        slug: String,
    },
    /// An `umbod inbox --id <key>` cited an entry key that is not
    /// registered in the topic's `INBOX.md`. Names the key so the PI
    /// (or LLM) can correct it.
    #[error("INBOX entry key `{key}` not found")]
    EntryKeyNotFound {
        /// The key as reported (canonical padded form).
        key: String,
    },
}

/// Result alias for fallible operations in this module.
pub type TopicsResult<T> = std::result::Result<T, TopicsError>;

fn io_err(path: &Path, source: std::io::Error) -> TopicsError {
    TopicsError::Io {
        path: path.display().to_string(),
        source,
    }
}

// ---------------------------------------------------------------------------
// Step 1: enumeration + INTENT/INBOX I/O
// ---------------------------------------------------------------------------

/// Walk `<project_root>/__threads__/*/` (depth 1) and return every topic
/// directory as a [`Topic`].
///
/// Skips:
/// - regular files at depth 1 (only directories are topics);
/// - directories whose name begins with `.` (e.g. `.DS_Store`-shaped
///   entries, hidden scratch dirs).
///
/// Output order is sorted by slug for determinism — callers that want a
/// different order should re-sort. Determinism matters because the
/// ranking pipeline in [`select_next_topic`] uses a stable sort and any
/// upstream non-determinism would leak into tiebreaks.
///
/// # Errors
///
/// - [`TopicsError::ThreadsRootMissing`] if `<project_root>/__threads__/`
///   is absent.
/// - [`TopicsError::Io`] for any other read failure.
/// - [`TopicsError::StatusParse`] if a topic's `STATUS.md` is missing,
///   malformed, or fails schema validation. Enumeration is *strict*:
///   one bad topic fails the whole call, with the first bad topic in
///   slug order. Callers that need partial results use
///   [`enumerate_topics_lenient`]; callers that name one topic use
///   [`load_topic`].
pub fn enumerate_topics(project_root: &Path) -> TopicsResult<Vec<Topic>> {
    let (topics, broken) = enumerate_topics_lenient(project_root)?;
    // `broken` is in slug order, so the first entry is the topic the
    // old strict walk stopped at.
    match broken.into_iter().next() {
        Some(first) => Err(first.into_error()),
        None => Ok(topics),
    }
}

/// Like [`enumerate_topics`], but a topic whose `STATUS.md` cannot be
/// read, parsed or validated is returned as a [`BrokenTopic`] instead of
/// aborting the walk.
///
/// Both vectors are sorted by slug. Every directory at depth 1 that
/// [`enumerate_topics`] would visit lands in exactly one of them.
///
/// # Errors
///
/// - [`TopicsError::ThreadsRootMissing`] if `<project_root>/__threads__/`
///   is absent.
/// - [`TopicsError::Io`] if `__threads__/` itself cannot be listed.
pub fn enumerate_topics_lenient(
    project_root: &Path,
) -> TopicsResult<(Vec<Topic>, Vec<BrokenTopic>)> {
    let threads_root = project_root.join(THREADS_DIR);
    if !threads_root.is_dir() {
        return Err(TopicsError::ThreadsRootMissing {
            project_root: project_root.display().to_string(),
        });
    }

    let mut slugs: Vec<(String, PathBuf)> = Vec::new();
    let entries = fs::read_dir(&threads_root).map_err(|source| io_err(&threads_root, source))?;
    for entry in entries {
        let entry = entry.map_err(|source| io_err(&threads_root, source))?;
        let file_type = entry
            .file_type()
            .map_err(|source| io_err(&entry.path(), source))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        // BORROW: `name` is an `OsString` owned by the iterator; we copy it
        // out as `String` once per directory.
        let Some(s) = name.to_str() else { continue };
        if s.starts_with('.') {
            continue;
        }
        slugs.push((s.to_owned(), entry.path()));
    }
    slugs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut topics: Vec<Topic> = Vec::with_capacity(slugs.len());
    let mut broken: Vec<BrokenTopic> = Vec::new();
    for (slug, root) in slugs {
        match topic_from_dir(slug, root) {
            Ok(topic) => topics.push(topic),
            Err(b) => broken.push(b),
        }
    }
    Ok((topics, broken))
}

/// Parse `<root>/STATUS.md` and build the [`Topic`] for directory `root`,
/// or describe why it cannot be built. The one place a `Topic` is
/// constructed from disk, so the strict, lenient and single-slug paths
/// cannot diverge.
fn topic_from_dir(slug: String, root: PathBuf) -> Result<Topic, BrokenTopic> {
    let status_path = root.join("STATUS.md");
    match state::parse_status(&status_path) {
        Ok((status, _body)) => Ok(Topic {
            slug,
            intent_path: root.join("INTENT.md"),
            inbox_path: root.join("INBOX.md"),
            questions_path: root.join("QUESTIONS.md"),
            status_path,
            cycles_dir: root.join("cycles"),
            root,
            status,
        }),
        Err(cause) => Err(BrokenTopic {
            slug,
            error: cause.to_string(),
            status_path,
            cause,
        }),
    }
}

/// Resolve exactly one topic by slug and parse only its `STATUS.md`.
///
/// This is how a command that names one topic finds it. Unlike
/// [`enumerate_topics`] it never opens a sibling's `STATUS.md`, so a
/// broken sibling cannot fail the command.
///
/// `slug` is matched against directory entry names exactly as
/// [`enumerate_topics`] lists them: byte-equal to the entry's name (so
/// `ALPHA` never reaches `alpha`, even on a case-insensitive file
/// system), a real directory (a symlink is not followed), not hidden,
/// directly under `__threads__/`. Nothing outside
/// `__threads__/` is ever read: a slug that is not a single path
/// component (`../alpha`, `a/b`, `..`, an empty string) can never name a
/// topic and is rejected as not found before any filesystem access.
///
/// Deliberately NOT gated on [`crate::matcher::SLUG_PATTERN`]: that
/// alphabet governs slugs `umbod init` mints, while `enumerate_topics`
/// has always listed any directory, including `_errands/` — a pattern
/// gate would make an existing topic unaddressable and change the exit
/// of a malformed slug from `E_NOTFOUND` to `E_ARGUMENT`.
///
/// # Errors
///
/// - [`TopicsError::ThreadsRootMissing`] if `<project_root>/__threads__/`
///   is absent.
/// - [`TopicsError::TopicNotFound`] if `slug` names no topic directory.
/// - [`TopicsError::Io`] if `__threads__/` cannot be listed.
/// - [`TopicsError::StatusParse`] if this topic's `STATUS.md` is
///   missing, malformed, or fails schema validation.
pub fn load_topic(project_root: &Path, slug: &str) -> TopicsResult<Topic> {
    let threads_root = project_root.join(THREADS_DIR);
    if !threads_root.is_dir() {
        return Err(TopicsError::ThreadsRootMissing {
            project_root: project_root.display().to_string(),
        });
    }
    let not_found = || TopicsError::TopicNotFound {
        slug: slug.to_owned(),
    };
    if !is_single_component(slug) || slug.starts_with('.') {
        return Err(not_found());
    }
    // The slug must equal a directory ENTRY NAME byte for byte, exactly
    // as the walk lists it. Opening `<threads>/<slug>` and asking the
    // file system is not enough: a case-insensitive file system (the
    // macOS default) opens `alpha/` for `ALPHA`, and the command would
    // then act on `alpha` under another name.
    let entries = fs::read_dir(&threads_root).map_err(|source| io_err(&threads_root, source))?;
    let mut root: Option<PathBuf> = None;
    for entry in entries {
        let entry = entry.map_err(|source| io_err(&threads_root, source))?;
        if entry.file_name() != std::ffi::OsStr::new(slug) {
            continue;
        }
        // `DirEntry::file_type` does not follow a symlink, like the walk.
        let file_type = entry
            .file_type()
            .map_err(|source| io_err(&entry.path(), source))?;
        if file_type.is_dir() {
            root = Some(entry.path());
        }
        break;
    }
    let Some(root) = root else {
        return Err(not_found());
    };
    topic_from_dir(slug.to_owned(), root).map_err(BrokenTopic::into_error)
}

/// `true` iff `slug` is one normal path component: non-empty, no
/// separator, not `.` or `..`, no NUL. Joining such a string onto
/// `__threads__/` cannot leave it.
fn is_single_component(slug: &str) -> bool {
    use std::path::Component;
    if slug.contains('\0') {
        return false;
    }
    let mut components = Path::new(slug).components();
    // EXHAUSTIVE: only a lone `Normal` component equal to `slug` is safe;
    // `RootDir`/`Prefix`/`CurDir`/`ParentDir` and multi-component paths
    // all fall to `false`.
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(c)), None) if c == std::ffi::OsStr::new(slug)
    )
}

/// Read `INTENT.md` for `topic` as UTF-8.
///
/// # Errors
///
/// Returns [`TopicsError::Io`] for any I/O failure including
/// `NotFound` — callers that want to treat a missing INTENT as "empty
/// brief" should map `NotFound` themselves.
pub fn read_intent(topic: &Topic) -> TopicsResult<String> {
    fs::read_to_string(&topic.intent_path).map_err(|source| io_err(&topic.intent_path, source))
}

/// Read `INBOX.md` for `topic` as UTF-8.
///
/// # Errors
///
/// See [`read_intent`].
pub fn read_inbox(topic: &Topic) -> TopicsResult<String> {
    fs::read_to_string(&topic.inbox_path).map_err(|source| io_err(&topic.inbox_path, source))
}

/// File name of the INBOX sidecar lock under `<topic_root>/.umbod/`.
const INBOX_LOCK_FILE: &str = "inbox.lock";

/// RAII guard for the per-topic INBOX lock. Dropping it releases the
/// advisory lock; the lock file itself is never removed (a stable
/// inode is the whole point).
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
/// (`.umbod/` is gitignored by `umbod init`), NOT on INBOX.md itself.
/// INBOX.md is replaced by rename on ack/clear; a writer blocked on the
/// flock of the OLD INBOX.md inode would wake up holding an unlinked
/// file and silently lose its entry. Every INBOX.md writer
/// ([`append_inbox`], [`clear_inbox`], and `inbox-ack`) must therefore
/// take this one lock for the whole read-modify-write.
///
/// # Errors
///
/// Returns [`TopicsError::Io`] if `.umbod/` cannot be created or the
/// lock file cannot be opened or locked.
pub(crate) fn lock_inbox(topic: &Topic) -> TopicsResult<InboxLock> {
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

/// Token parse for one `N-` + ASCII-digits line (no anchoring).
///
/// Private companion of [`entry_header_rank`] — the anchored header-pair
/// predicate is the only caller, so no other site can mistake a bare
/// `N-7` body line for a key.
fn entry_key_token(line: &str) -> Option<u32> {
    let rest = line.trim().strip_prefix("N-")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u32>().ok()
}

/// True when `line` parses as an ISO-8601 timestamp (RFC 3339).
fn is_timestamp_line(line: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(line.trim()).is_ok()
}

/// Shared anchored entry-header predicate (lead design boundary rule).
///
/// An entry starts only at a *header pair*: a whole line matching `N-` +
/// digits immediately followed by its ISO-8601 timestamp line. Returns
/// the key's rank (`N-7` → 7, `N-001` → 1) when `key_line`/`ts_line` form
/// such a pair; `None` otherwise.
///
/// Callers apply this as the entry boundary wherever it appears — see
/// [`parse_inbox`]. A body line that happens to look like `N-<digits>`
/// is therefore body text — never a key, never an entry boundary, never
/// a mint input — unless it is itself immediately followed by an
/// ISO-8601 line, which is indistinguishable from a real entry.
fn entry_header_rank(key_line: &str, ts_line: &str) -> Option<u32> {
    if !is_timestamp_line(ts_line) {
        return None;
    }
    entry_key_token(key_line)
}

/// Segment raw INBOX text into its unkeyed prefix plus keyed entries.
///
/// Boundary rule (locked): an entry starts only at a *header pair* —
/// a whole line matching `N-` + digits immediately followed by its
/// ISO-8601 timestamp line ([`entry_header_rank`]). Everything after
/// that pair up to the *next* header pair is body, including blank
/// lines: an interior blank is body text, not an entry separator. A
/// body line that merely looks like `N-<digits>` is body, never a key.
///
/// (The only irreducible ambiguity is a body that itself contains a
/// header pair — `N-007\n<ISO-8601>` — which is byte-identical to a
/// real entry and is treated as one. A lone `N-7` / `N-007` line can
/// not.)
fn parse_inbox(inbox_text: &str) -> (String, Vec<InboxEntry>) {
    let lines: Vec<&str> = inbox_text.lines().collect();
    let mut prefix = String::new();
    let mut entries: Vec<InboxEntry> = Vec::new();
    let mut cur: Option<InboxEntry> = None;

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        // A header pair needs the line behind this one to be an ISO ts.
        let is_header = lines
            .get(i + 1)
            .is_some_and(|nxt| entry_header_rank(line, nxt).is_some());

        if is_header {
            let rank = entry_header_rank(line, lines[i + 1]).unwrap_or(0);
            if let Some(done) = cur.take() {
                entries.push(finish_entry(done));
            }
            cur = Some(InboxEntry {
                key: crate::questions::format_id("N-", rank),
                timestamp: lines[i + 1].to_owned(),
                body: String::new(),
                raw: String::new(),
            });
            i += 2;
            continue;
        }

        match &mut cur {
            Some(e) => {
                // Body line — blank lines included (see the rule above).
                if !e.body.is_empty() {
                    e.body.push('\n');
                }
                e.body.push_str(line);
            }
            None => {
                // Unkeyed leader (e.g. `# Inbox`), before any entry.
                prefix.push_str(line);
                prefix.push('\n');
            }
        }
        i += 1;
    }
    if let Some(done) = cur.take() {
        entries.push(finish_entry(done));
    }
    (prefix, entries)
}

/// Drop a trailing blank body separator and materialise `raw`.
///
/// Entry bodies keep interior blank lines; only the blank(s) that
/// separate this entry from the next one are separators, so they are
/// trimmed before the body is frozen into [`InboxEntry`].
fn finish_entry(mut entry: InboxEntry) -> InboxEntry {
    while entry
        .body
        .lines()
        .next_back()
        .is_some_and(|l| l.trim().is_empty())
    {
        // Pop the trailing blank line, including its `\n`.
        let cut = entry.body.trim_end_matches('\n').rfind('\n').map_or(0, |p| p + 1);
        entry.body.truncate(cut);
    }
    entry.body = entry.body.trim_end_matches('\n').to_owned();

    let mut raw = String::new();
    raw.push_str(&entry.key);
    raw.push('\n');
    raw.push_str(&entry.timestamp);
    raw.push('\n');
    if !entry.body.is_empty() {
        raw.push_str(&entry.body);
        raw.push('\n');
    }
    entry.raw = raw;
    entry
}

/// Mint the next `N-` entry-key index from existing INBOX text.
///
/// Shared max+1 mint (`crate::questions::mint_next_id`) — the same rule
/// `next_q_id` uses for `Q-`. Returns `N-001` when the inbox is empty.
/// Scans only true header keys ([`parse_inbox`]), so a body line `N-7`
/// cannot inflate the mint.
pub fn next_entry_key(inbox_text: &str) -> String {
    let ranks = parse_inbox(inbox_text)
        .1
        .iter()
        .filter_map(|e| entry_key_token(&e.key))
        .collect::<Vec<_>>();
    crate::questions::mint_next_id("N-", ranks)
}

/// Append `entry` at end-of-INBOX under an already-open handle.
///
/// Shared tail used by [`append_inbox`], [`append_inbox_with_next_key`],
/// and [`edit_inbox_entry`] so all write paths stay byte-identical
/// (leading `\n` when needed, trailing `\n` when needed, `sync_data`).
fn write_entry_at_end(file: &mut fs::File, path: &Path, entry: &str) -> TopicsResult<()> {
    // Determine whether we need a leading newline before our entry.
    file.seek(SeekFrom::End(0))
        .map_err(|source| io_err(path, source))?;
    let len = file
        .metadata()
        .map_err(|source| io_err(path, source))?
        .len();
    let needs_leading_newline = if len == 0 {
        false
    } else {
        // Read the last byte to test whether it's already `\n`.
        // INDEX: read a 1-byte tail buffer. Empty-file branch is handled
        // above so `len >= 1` here, and `seek(End(-1))` is in-range.
        file.seek(SeekFrom::End(-1))
            .map_err(|source| io_err(path, source))?;
        let mut tail = [0u8; 1];
        file.read_exact(&mut tail)
            .map_err(|source| io_err(path, source))?;
        tail[0] != b'\n'
    };
    file.seek(SeekFrom::End(0))
        .map_err(|source| io_err(path, source))?;

    if needs_leading_newline {
        file.write_all(b"\n")
            .map_err(|source| io_err(path, source))?;
    }
    file.write_all(entry.as_bytes())
        .map_err(|source| io_err(path, source))?;
    if !entry.ends_with('\n') {
        file.write_all(b"\n")
            .map_err(|source| io_err(path, source))?;
    }
    file.sync_data()
        .map_err(|source| io_err(path, source))?;
    Ok(())
}

/// Append `entry` to `topic`'s INBOX.md under the per-topic INBOX lock
/// (R01 §"INBOX semantics" — every mutator runs under a per-topic
/// advisory lock so concurrent `umbod inbox` invocations and an
/// `inbox-ack` cannot corrupt or lose entries).
///
/// Behaviour:
/// 1. Acquire [`lock_inbox`] (sidecar lock, released on drop).
/// 2. Open (or create) INBOX.md with `read | write | create`.
/// 3. Ensure the existing content ends with `\n` so the appended entry
///    starts on its own line. (Empty file is left untouched.)
/// 4. Write `entry`. If `entry` does not already end with `\n`, a single
///    trailing newline is appended.
/// 5. `sync_data` to flush bytes before releasing the lock.
///
/// # Errors
///
/// Returns [`TopicsError::Io`] for any open/lock/write failure.
pub fn append_inbox(topic: &Topic, entry: &str) -> TopicsResult<()> {
    let path = &topic.inbox_path;
    let _lock = lock_inbox(topic)?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|source| io_err(path, source))?;
    write_entry_at_end(&mut file, path, entry)
}

/// Mint the next `N-` entry key under [`lock_inbox`] and append the
/// entry `build` produces from it.
///
/// The mint and the write share one lock, so two concurrent appends
/// cannot both observe the same max key. `build` receives the minted
/// key (`N-001`, …) and returns the full entry block (the key line must
/// be included). Returns the minted key.
///
/// # Errors
///
/// Returns [`TopicsError::Io`] for any open/lock/write failure.
pub fn append_inbox_with_next_key<F>(topic: &Topic, build: F) -> TopicsResult<String>
where
    F: FnOnce(&str) -> String,
{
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

    let key = next_entry_key(&existing);
    let entry = build(&key);
    write_entry_at_end(&mut file, path, &entry)?;
    Ok(key)
}

/// Canonicalize a caller-typed entry key to its stored padded form.
///
/// `N-1` resolves to `N-001` — the same rank-parse-then-`format_id` rule
/// `canonicalize_q_id` applies to question ids. An id that does not
/// parse as `N-<digits>` (already canonical, or genuinely malformed)
/// passes through unchanged so callers report "not found" with the
/// caller's spelling rather than guessing.
#[must_use]
pub fn canonicalize_entry_key(key: &str) -> String {
    key.strip_prefix("N-")
        .and_then(|s| s.parse::<u32>().ok())
        .map(|rank| crate::questions::format_id("N-", rank))
        .unwrap_or_else(|| key.to_owned())
}

/// One parsed INBOX entry block: its canonical key, timestamp, and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEntry {
    /// Canonical zero-padded key (`N-001`).
    pub key: String,
    /// The entry's ISO-8601 timestamp line (verbatim).
    pub timestamp: String,
    /// Body text (may be empty; preserves internal newlines).
    pub body: String,
    /// The full original block, as read (sans trailing blank lines).
    pub raw: String,
}

/// Split INBOX content into keyed entry blocks.
///
/// Each entry starts at a *header pair* ([`entry_header_rank`] —
/// `N-NNN` immediately followed by its ISO-8601 timestamp line). Body
/// is free text after that pair up to the next header pair: a body
/// line that looks like `N-<digits>` is body text, never a key, and
/// interior blank lines stay in the body (only the blank(s) that
/// separate this entry from the next are separators).
/// Unkeyed prefix / legacy blocks are skipped (an INBOX written before
/// the key index existed cannot be targeted by `--id`).
#[must_use]
pub fn parse_inbox_entries(inbox_text: &str) -> Vec<InboxEntry> {
    parse_inbox(inbox_text).1
}

/// Rebuild an [`InboxEntry`] with a new body, preserving key and
/// timestamp. The returned block ends with `\n`.
#[must_use]
fn rebuild_entry(entry: &InboxEntry, body: &str) -> String {
    let mut out = String::new();
    out.push_str(&entry.key);
    out.push('\n');
    out.push_str(&entry.timestamp);
    out.push('\n');
    let body = body.trim_end_matches('\n');
    if !body.is_empty() {
        out.push_str(body);
        out.push('\n');
    }
    out
}

/// Rebuild the whole INBOX from a prefix plus per-entry blocks, each
/// followed by one blank line.
#[must_use]
fn render_inbox_from_entries(prefix: &str, bodies: &[String]) -> String {
    let mut out = String::new();
    if !prefix.trim().is_empty() {
        out.push_str(prefix.trim_end_matches('\n'));
        out.push_str("\n\n");
    }
    for body in bodies {
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

/// Extract the non-entry prefix (e.g. `# Inbox`) from raw INBOX text.
#[must_use]
fn inbox_prefix(inbox_text: &str) -> String {
    parse_inbox(inbox_text).0
}

/// Write mode for [`edit_inbox_entry`].
// EXHAUSTIVE: the two targeted write modes (`--overwrite` /
// targeted `--append`) are the design plan's closed edit surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxEditMode {
    /// Replace the targeted entry's body entirely.
    Overwrite,
    /// Concatenate text onto the targeted entry's body.
    Append,
}

/// Edit the body of the entry whose key is `id` under [`lock_inbox`].
///
/// `Overwrite` replaces the targeted entry's body; `Append` concatenates
/// `text` onto it on a new line. Key and timestamp stay intact either
/// way. `id` is canonicalized the same way question ids are
/// (`N-1` → `N-001`). Returns the canonical key that was edited.
///
/// # Errors
///
/// Returns [`TopicsError::EntryKeyNotFound`] when `id` names no entry,
/// or [`TopicsError::Io`] for any lock/read/write failure.
pub fn edit_inbox_entry(
    topic: &Topic,
    id: &str,
    mode: InboxEditMode,
    text: &str,
) -> TopicsResult<String> {
    let path = &topic.inbox_path;
    let _lock = lock_inbox(topic)?;
    let existing = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(io_err(path, source)),
    };

    let canonical = canonicalize_entry_key(id);
    let entries = parse_inbox_entries(&existing);
    let Some(target) = entries.iter().find(|e| e.key == canonical) else {
        return Err(TopicsError::EntryKeyNotFound { key: canonical });
    };

    let new_body = match mode {
        InboxEditMode::Overwrite => text.trim().to_owned(),
        InboxEditMode::Append => {
            let trimmed = text.trim();
            let current = target.body.trim();
            if current.is_empty() {
                trimmed.to_owned()
            } else if trimmed.is_empty() {
                current.to_owned()
            } else {
                format!("{current}\n{trimmed}")
            }
        }
    };

    let bodies: Vec<String> = entries
        .iter()
        .map(|e| {
            if e.key == canonical {
                rebuild_entry(e, &new_body)
            } else {
                // Round-trip the untouched entries' bodies; key and
                // timestamp are already in `e`.
                rebuild_entry(e, &e.body)
            }
        })
        .collect();

    let prefix = inbox_prefix(&existing);
    let new_content = render_inbox_from_entries(&prefix, &bodies);
    crate::fs_util::write_atomic(path, new_content.as_bytes())
        .map_err(|source| io_err(path, source))?;
    Ok(canonical)
}

/// Read-and-clear `topic`'s INBOX.md, returning the prior contents.
///
/// If `archived_to` is `Some(path)`, the prior contents are written to
/// `path` (atomically: temp + rename) before INBOX.md is replaced. The
/// archive write and the clear both happen under [`lock_inbox`], so a
/// concurrent `append_inbox` cannot interleave between archive and
/// clear.
///
/// Behaviour:
/// 1. Acquire [`lock_inbox`].
/// 2. Read the entire INBOX.md into memory (a missing file reads as
///    `""`).
/// 3. If `archived_to` is `Some`, write content to that path
///    (creating parent directories as needed) atomically.
/// 4. Replace INBOX.md with an empty file by temp + rename, so a crash
///    can never leave it half-written. The lock is released on drop.
///
/// # Errors
///
/// Returns [`TopicsError::Io`] for any lock/read/write/rename failure,
/// or for failure creating the parent of `archived_to`.
pub fn clear_inbox(topic: &Topic, archived_to: Option<&Path>) -> TopicsResult<String> {
    let path = &topic.inbox_path;
    let _lock = lock_inbox(topic)?;

    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(io_err(path, source)),
    };

    if let Some(archive_path) = archived_to {
        if let Some(parent) = archive_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|source| io_err(parent, source))?;
            }
        }
        // Atomic write: temp + rename (same dir for cross-FS safety).
        crate::fs_util::write_atomic(archive_path, content.as_bytes())
            .map_err(|source| io_err(archive_path, source))?;
    }

    // Replace the live INBOX by rename; never truncate in place.
    crate::fs_util::write_atomic(path, b"").map_err(|source| io_err(path, source))?;
    Ok(content)
}

// ---------------------------------------------------------------------------
// Step 3: ranking
// ---------------------------------------------------------------------------

/// Provider for a topic's most recent cycle mtime.
///
/// `last_cycle_at` is the max mtime of `cycles/cycle-NNN/HANDOFF.md`
/// per R01's "no cached fields" rule. The concrete implementation lives
/// in `module_cycles` (later leaf); this trait lets [`select_next_topic`]
/// be unit-testable in isolation by accepting a stub.
// TRAIT_OBJECT: ranking takes `&dyn CycleClock` so `umbod next` can pass
// the production implementation while tests pass a deterministic stub
// without touching the filesystem. Static dispatch via a generic
// parameter would force every caller of `select_next_topic` to be
// generic, which is unnecessary friction here.
pub trait CycleClock {
    /// Return the latest cycle mtime for `topic`, or `None` if the topic
    /// has no completed cycle yet.
    fn last_cycle_mtime(&self, topic: &Topic) -> Option<SystemTime>;
}

/// Stable ranking key: `(priority_rank, first_cycle_bump, last_cycle_at)`.
///
/// Lower tuples sort first. Encoded so that:
/// - `priority_rank`: `High = 0`, `Normal = 1`, `Low = 2` — High wins.
/// - `first_cycle_bump`: `0` when the topic has no `cycles/` yet,
///   `1` otherwise — first-cycle topics float to the top of their tier.
/// - `last_cycle_at`: oldest first (`SystemTime::UNIX_EPOCH` for `None`,
///   which is consistent with "treat absent as ancient" — but
///   first-cycle topics already win on the second key so this only
///   tiebreaks within the established-tier slice).
///
/// `pub(crate)` (rather than private) so [`crate::selection::select_ranked`]
/// can reuse the exact same tuple — the ranking key is unchanged by the
/// `shared_selection_predicate` consolidation; only the eligibility
/// filter that runs before this sort moved into `crate::selection`.
pub(crate) fn rank_key(topic: &Topic, clock: &dyn CycleClock) -> (u8, u8, SystemTime) {
    let priority_rank = match topic.status.priority {
        Priority::High => 0u8,
        Priority::Normal => 1u8,
        Priority::Low => 2u8,
    };
    let first_cycle_bump = if topic.is_first_cycle() { 0u8 } else { 1u8 };
    let mtime = clock
        .last_cycle_mtime(topic)
        .unwrap_or(SystemTime::UNIX_EPOCH);
    (priority_rank, first_cycle_bump, mtime)
}

/// Pick the next topic the LLM will work on, per R01's ranking algorithm.
///
/// Steps (matching the design plan §"Topic selection"):
/// 1. Filter to eligible topics via [`crate::selection::topic_eligibility`]:
///    `active` and `pi-reviewed` states with zero open hard questions.
///    The latter is a topic the PI acked (`umbod ack`) — picked up like
///    `active` and consumed back to `active` at begin-cycle.
/// 2. Sort by priority (High > Normal > Low).
/// 3. Within each priority tier, first-cycle topics (no `cycles/` dir)
///    win the tiebreak.
/// 4. Within the established slice, oldest `last_cycle_at` wins.
///
/// Delegates to [`crate::selection::select_ranked`] — the single shared
/// predicate also used by `commands::pi::next` — so eligibility is
/// computed in exactly one place (`shared_selection_predicate`
/// consolidation). Returns `None` iff zero topics are eligible.
#[must_use]
pub fn select_next_topic(topics: Vec<Topic>, clock: &dyn CycleClock) -> Option<Topic> {
    crate::selection::select_ranked(topics, clock)
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_umbod_project_true_when_threads_dir_present() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(THREADS_DIR)).expect("mkdir __threads__");
        assert!(is_umbod_project(dir.path()));
    }

    #[test]
    fn is_umbod_project_false_when_threads_dir_absent() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!is_umbod_project(dir.path()));
    }

    #[test]
    fn is_umbod_project_false_when_threads_is_a_file_not_a_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(THREADS_DIR), b"not a directory").expect("write file");
        assert!(
            !is_umbod_project(dir.path()),
            "a `__threads__` that is a plain file must not count as a project root"
        );
    }

    /// Regression guard: [`is_umbod_project`] must stay the cheap
    /// directory check, never delegating to the strict
    /// [`enumerate_topics`] — a topic dir with a malformed `STATUS.md`
    /// must still be discoverable as a project root.
    #[test]
    fn is_umbod_project_true_even_with_malformed_topic_status() {
        let dir = tempfile::tempdir().expect("tempdir");
        let threads = dir.path().join(THREADS_DIR);
        std::fs::create_dir_all(threads.join("bad-topic")).expect("mkdir topic");
        std::fs::write(threads.join("bad-topic").join("STATUS.md"), "not valid frontmatter")
            .expect("write malformed STATUS.md");

        assert!(
            is_umbod_project(dir.path()),
            "is_umbod_project must not choke on a malformed STATUS.md"
        );
        assert!(
            enumerate_topics(dir.path()).is_err(),
            "sanity: enumerate_topics IS strict and fails on the same fixture"
        );
    }
}
