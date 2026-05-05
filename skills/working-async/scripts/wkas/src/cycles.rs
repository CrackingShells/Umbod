//! Cycle directory lifecycle: numbering, latest-cycle lookup, mtime, dir
//! creation, orphan detection.
//!
//! A *cycle* is one LLM-driven turn on a single topic, persisted as a
//! directory `__threads__/<slug>/cycles/cycle-NNN/` (zero-padded to three
//! digits). Cycles are append-only: once `wkas finish-cycle` writes the
//! per-cycle artifacts (HANDOFF / WORKLOG / ARTIFACTS) and stamps the
//! `cycle/<slug>/<NNN>` lightweight tag, the directory must never be
//! edited again. The protocol guarantees this so `git checkout
//! cycle/<slug>/<NNN>` reproduces the cycle byte-for-byte.
//!
//! This module covers Step 1 of the leaf:
//! - [`next_cycle_number`] / [`latest_cycle`] — index the existing dirs.
//! - [`last_cycle_mtime`] — mtime of `cycle-(max)/HANDOFF.md` for the
//!   `wkas next` ranking input.
//! - [`create_cycle_dir`] — create `cycle-NNN/`; refuse to clobber.
//! - [`detect_orphan_cycle`] — find a finalized-on-disk cycle dir whose
//!   `cycle/<slug>/<N>` tag is missing (= prior crash).
//!
//! Later steps in this module add HANDOFF/ARTIFACTS/WORKLOG writers, the
//! immutability hash check, and concurrent-edit drift detection.

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use git2::Repository;

use crate::git_ops::{list_cycle_tags, GitOpsError};
use crate::topics::Topic;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure modes for the cycle-lifecycle surface.
// EXHAUSTIVE: every external failure path the cycle module exposes is
// enumerated below. New variants signal a protocol-visible addition
// (e.g. immutability-hash drift in Step 3, concurrent-edit detection in
// Step 4).
#[derive(Debug, thiserror::Error)]
pub enum CyclesError {
    /// I/O failure reading or writing under the cycles directory.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Caller-supplied cycle number conflicts with an on-disk directory
    /// that already exists.
    #[error("cycle directory `{path}` already exists; cycles are append-only")]
    CycleDirExists {
        /// Path that already existed.
        path: String,
    },
    /// Cycle directory has been hand-edited after `finish-cycle` finalized
    /// its hash. Surfaces a precise diagnostic so the PI can audit the
    /// drift.
    #[error("cycle dir immutability violation at `{path}`: {message}")]
    ImmutabilityDrift {
        /// Cycle directory path that drifted.
        path: String,
        /// Human-readable diagnostic (which file changed, expected vs
        /// observed digest).
        message: String,
    },
    /// PI overwrote one or more PI files between `begin-cycle` and
    /// `finish-cycle`. Caller must reconcile (typically by aborting the
    /// cycle and re-beginning).
    #[error("concurrent PI edit detected: {} file(s) drifted", report.drifted_files.len())]
    ConcurrentPiEdit {
        /// Drift summary returned by [`detect_concurrent_pi_edit`].
        report: DriftReport,
    },
    /// Frontmatter validation failed (Step 2 writers).
    #[error("invalid HANDOFF frontmatter at `{path}`: {message}")]
    InvalidHandoff {
        /// Path to the HANDOFF.md that failed validation.
        path: String,
        /// Human-readable diagnostic.
        message: String,
    },
    /// `serde_yaml` rejected a frontmatter block (Step 2 writers).
    #[error("YAML error on `{path}`: {source}")]
    Yaml {
        /// Path to the file containing malformed YAML.
        path: String,
        /// Underlying serde_yaml error.
        #[source]
        source: serde_yaml::Error,
    },
    /// Underlying `git_ops` failure (tag enumeration, snapshot ref read).
    #[error(transparent)]
    GitOps(#[from] GitOpsError),
}

/// Result alias for fallible operations in this module.
pub type CyclesResult<T> = std::result::Result<T, CyclesError>;

fn io_err(path: &std::path::Path, source: std::io::Error) -> CyclesError {
    CyclesError::Io {
        path: path.display().to_string(),
        source,
    }
}

// ---------------------------------------------------------------------------
// Drift report (used by Step 4; kept here so the typed error variant can
// reference the shape from Step 1 onward)
// ---------------------------------------------------------------------------

/// Summary returned by [`detect_concurrent_pi_edit`].
///
/// Empty `drifted_files` plus an empty `diff_summary` means "no drift
/// observed". Callers convert a non-empty report into
/// [`CyclesError::ConcurrentPiEdit`] at finish-cycle time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DriftReport {
    /// PI-file paths (basenames such as `INTENT.md`) whose bytes differ
    /// between the begin-cycle snapshot and the current working tree.
    pub drifted_files: Vec<PathBuf>,
    /// Human-readable diff summary suitable for direct surfacing to the
    /// PI. Empty when [`Self::drifted_files`] is empty.
    pub diff_summary: String,
}

impl DriftReport {
    /// `true` iff no PI file drifted.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.drifted_files.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Cycle dir name helpers
// ---------------------------------------------------------------------------

/// Format the canonical zero-padded cycle directory basename.
///
/// Zero-pads to three digits for `n < 1000`; uses the natural width for
/// `n >= 1000`. This matches the protocol's `cycle-001` … `cycle-999`,
/// `cycle-1000` progression and the [`crate::git_ops::cycle_tag_name`]
/// scheme.
#[must_use]
pub fn cycle_dir_name(n: u32) -> String {
    format!("cycle-{n:03}")
}

/// Path to `<topic_root>/cycles/cycle-NNN/`.
#[must_use]
pub fn cycle_dir_path(topic: &Topic, n: u32) -> PathBuf {
    topic.cycles_dir.join(cycle_dir_name(n))
}

/// Iterate `cycles/cycle-NNN/` subdirs of `topic` and return every
/// successfully-parsed cycle number.
///
/// Skips entries that are not directories or whose name does not match
/// `cycle-<u32>`. The output order is unspecified; callers that care
/// should sort.
///
/// # Errors
///
/// Returns [`CyclesError::Io`] for any non-`NotFound` directory read
/// failure. A missing `cycles/` directory is treated as "no cycles yet"
/// and yields an empty `Vec` rather than an error — first-cycle topics
/// have no `cycles/` dir on disk.
fn enumerate_cycle_numbers(topic: &Topic) -> CyclesResult<Vec<u32>> {
    let entries = match fs::read_dir(&topic.cycles_dir) {
        Ok(it) => it,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(&topic.cycles_dir, e)),
    };
    let mut out: Vec<u32> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| io_err(&topic.cycles_dir, source))?;
        let file_type = entry
            .file_type()
            .map_err(|source| io_err(&entry.path(), source))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        // BORROW: `name` is an `OsString` owned by the iterator; the
        // `to_str` borrow only feeds the `cycle-` prefix test and the
        // numeric parse, neither of which retains the slice.
        let Some(s) = name.to_str() else { continue };
        let Some(num_str) = s.strip_prefix("cycle-") else {
            continue;
        };
        let Ok(n) = num_str.parse::<u32>() else {
            continue;
        };
        out.push(n);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Step 1: cycle dir lifecycle
// ---------------------------------------------------------------------------

/// Return the next available cycle number for `topic`.
///
/// Returns `0` for first-cycle topics (no `cycles/` directory or no
/// `cycle-NNN/` subdir yet); otherwise returns `max(existing) + 1`.
///
/// Numbering is monotone across the topic's lifetime — gaps from
/// aborted cycles are *not* reused, so the cycle index is also a
/// stable identifier in HANDOFF / tag refs / snapshot refs.
///
/// # Errors
///
/// See [`enumerate_cycle_numbers`].
pub fn next_cycle_number(topic: &Topic) -> CyclesResult<u32> {
    let existing = enumerate_cycle_numbers(topic)?;
    Ok(existing.into_iter().max().map_or(0, |m| m.saturating_add(1)))
}

/// Return the highest cycle number on disk for `topic`, or `None` when
/// no cycles have been written yet.
///
/// # Errors
///
/// See [`enumerate_cycle_numbers`].
pub fn latest_cycle(topic: &Topic) -> CyclesResult<Option<u32>> {
    let existing = enumerate_cycle_numbers(topic)?;
    Ok(existing.into_iter().max())
}

/// Return the modification time of `cycles/cycle-(max)/HANDOFF.md`, or
/// `None` if no cycle (or no HANDOFF in the latest cycle) exists.
///
/// Used by [`crate::topics::CycleClock`] / [`crate::topics::select_next_topic`]
/// to break ties within a priority tier ("oldest cycle wins").
///
/// # Errors
///
/// - [`CyclesError::Io`] for any non-`NotFound` failure stat'ing the
///   HANDOFF file. A missing HANDOFF on disk (e.g. cycle dir created
///   but `finish-cycle` never wrote it) is treated as `None`, not an
///   error — that's the orphan-cycle case handled by
///   [`detect_orphan_cycle`].
pub fn last_cycle_mtime(topic: &Topic) -> CyclesResult<Option<SystemTime>> {
    let Some(n) = latest_cycle(topic)? else {
        return Ok(None);
    };
    let handoff = cycle_dir_path(topic, n).join("HANDOFF.md");
    match fs::metadata(&handoff) {
        Ok(meta) => match meta.modified() {
            Ok(t) => Ok(Some(t)),
            // Filesystem doesn't track mtime → treat as None rather than
            // bubbling. Keeps `wkas next` selection working on exotic FSes.
            Err(_) => Ok(None),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(&handoff, e)),
    }
}

/// Create `cycles/cycle-NNN/` for `topic`. Refuses if the directory
/// already exists — cycles are append-only.
///
/// Creates `cycles/` itself if missing. Returns the absolute path of
/// the created directory so the caller can hand it directly to the
/// HANDOFF / WORKLOG / ARTIFACTS writers.
///
/// # Errors
///
/// - [`CyclesError::CycleDirExists`] when the target directory is
///   already on disk. The caller must `wkas abort-cycle` first
///   (recovery path) or pick a fresh number via [`next_cycle_number`].
/// - [`CyclesError::Io`] for any other filesystem failure (parent
///   create, mkdir).
pub fn create_cycle_dir(topic: &Topic, n: u32) -> CyclesResult<PathBuf> {
    let target = cycle_dir_path(topic, n);
    if target.exists() {
        return Err(CyclesError::CycleDirExists {
            path: target.display().to_string(),
        });
    }
    // Ensure parent `cycles/` exists; first-cycle topics will be missing it.
    fs::create_dir_all(&topic.cycles_dir).map_err(|source| io_err(&topic.cycles_dir, source))?;
    fs::create_dir(&target).map_err(|source| io_err(&target, source))?;
    Ok(target)
}

/// Return the cycle number of an orphan cycle, if any.
///
/// An *orphan* is a cycle directory present on disk whose corresponding
/// `cycle/<slug>/<N>` lightweight tag is missing — i.e. `finish-cycle`
/// crashed (or was killed) after writing the artifacts but before the
/// final tag stamp.
///
/// The check considers only the *latest* on-disk cycle (highest
/// numbered). Earlier missing tags are not orphans in the protocol's
/// sense; they would imply a non-monotone failure scenario the abort
/// path explicitly forbids.
///
/// Returns `Ok(None)` when:
/// - `cycles/` is empty or absent;
/// - the latest on-disk cycle has its `cycle/<slug>/<N>` tag.
///
/// Returns `Ok(Some(n))` when the latest on-disk cycle `n` lacks its
/// tag — caller invokes `wkas abort-cycle` (or the user's explicit
/// crash-recovery path) before retrying `begin-cycle`.
///
/// # Errors
///
/// - [`CyclesError::Io`] for filesystem failures enumerating cycle dirs.
/// - [`CyclesError::GitOps`] for any libgit2 failure listing tags.
pub fn detect_orphan_cycle(topic: &Topic, repo: &Repository) -> CyclesResult<Option<u32>> {
    let Some(latest_on_disk) = latest_cycle(topic)? else {
        return Ok(None);
    };
    let tags = list_cycle_tags(repo, &topic.slug)?;
    let tagged: std::collections::HashSet<u32> = tags.into_iter().map(|(n, _)| n).collect();
    if tagged.contains(&latest_on_disk) {
        Ok(None)
    } else {
        Ok(Some(latest_on_disk))
    }
}
