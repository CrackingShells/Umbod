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
//! - [`read_intent`] — plain-text read of `INTENT.md`.
//! - [`select_next_topic`] — pure ranking function for `umbod next` (Step 3).
//!
//! `_errands/` is treated as a normal topic per the design plan: nothing in
//! this module special-cases it.

use std::fs;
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
