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
//! Step 1 — cycle directory lifecycle:
//! - [`next_cycle_number`] / [`latest_cycle`] — index the existing dirs.
//! - [`last_cycle_mtime`] — mtime of `cycle-(max)/HANDOFF.md` for the
//!   `wkas next` ranking input.
//! - [`create_cycle_dir`] — create `cycle-NNN/`; refuse to clobber.
//! - [`detect_orphan_cycle`] — find a finalized-on-disk cycle dir whose
//!   `cycle/<slug>/<N>` tag is missing (= prior crash).
//!
//! Step 2 — HANDOFF / ARTIFACTS / WORKLOG writers:
//! - [`HandoffFrontmatter`] — typed YAML frontmatter for HANDOFF.md.
//! - [`Outcome`] — re-export of [`crate::cli::CycleOutcome`] so the
//!   library and CLI agree on the closed set without duplication.
//! - [`FinishCycleArgs`] — typed library-level arguments to
//!   [`write_cycle_files`].
//! - [`write_cycle_files`] — atomic writer for the three per-cycle files,
//!   followed by a best-effort read-only chmod for immutability.
//! - [`validate_handoff`] — re-parse + schema-check.
//!
//! Later steps in this module add the immutability hash check (Step 3)
//! and concurrent-edit drift detection (Step 4).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use git2::Repository;
use serde::{Deserialize, Serialize};

use crate::git_ops::{list_cycle_tags, GitOpsError};
use crate::topics::Topic;

/// Re-export of the CLI's [`crate::cli::CycleOutcome`] under the
/// library-level name [`Outcome`]. The leaf spec asks for a single
/// canonical enum; mirroring via type alias keeps `cli.rs` as the one
/// source of truth (clap-derived `ValueEnum`, serde kebab-case
/// `rename_all`) and lets cycle-module callers spell the type as
/// `Outcome` per the design plan's HANDOFF schema field name.
pub type Outcome = crate::cli::CycleOutcome;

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

// ---------------------------------------------------------------------------
// Step 2: HANDOFF.md / ARTIFACTS.md / WORKLOG.md writers
// ---------------------------------------------------------------------------

/// Typed view of the YAML frontmatter at the top of `HANDOFF.md`.
///
/// Matches R01 §"finish-cycle" verbatim:
///
/// ```yaml
/// cycle: <u32>
/// topic: <slug>
/// artifacts: [paths]
/// roadmap_refs: [paths]
/// next_decision: "..."
/// outcome: open | proposed-resolution | blocked-on-questions | escalated
/// ```
///
/// `Outcome` serialises kebab-case via [`crate::cli::CycleOutcome`]'s
/// `serde(rename_all = "kebab-case")`. Field order on disk follows the
/// declaration order below; serde_yaml emits keys in struct order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffFrontmatter {
    /// Cycle number — must equal the directory's `cycle-NNN` numeric suffix.
    pub cycle: u32,
    /// Topic slug — must equal the parent topic's directory name.
    pub topic: String,
    /// Artifact paths (reports, code) produced this cycle.
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// `__roadmap__/` references for `dirtree-rdm`.
    #[serde(default)]
    pub roadmap_refs: Vec<String>,
    /// Concise next-cycle decision pointer surfaced in `wkas asks`.
    pub next_decision: String,
    /// Cycle outcome (drives the topic FSM transition).
    pub outcome: Outcome,
}

/// Library-level inputs to [`write_cycle_files`].
///
/// Parallel to the clap-derived `Command::FinishCycle` variant in
/// [`crate::cli`]; that variant carries the wire-level CLI fields (e.g.
/// `escalation_reason`, `no_tag`) that drive control flow in the
/// command handler. This struct is the *file-writing* contract — the
/// minimal data needed to produce HANDOFF / ARTIFACTS / WORKLOG. The
/// CLI handler in a later leaf will distil `Command::FinishCycle` into
/// a [`FinishCycleArgs`] and pass it here.
///
/// Borrows are `&str` / `&[String]` / `&Path` rather than owned values
/// so the CLI layer can pass without cloning.
#[derive(Debug, Clone, Copy)]
pub struct FinishCycleArgs<'a> {
    /// `next_decision` text recorded verbatim in HANDOFF.
    pub next_decision: &'a str,
    /// Artifact paths (relative to the project root, by convention).
    pub artifacts: &'a [String],
    /// `__roadmap__/` references touched this cycle.
    pub roadmap_refs: &'a [String],
    /// Path to the worklog file authored during the cycle. Its bytes are
    /// copied verbatim into `<cycle_dir>/WORKLOG.md`.
    pub worklog_file: &'a Path,
    /// Cycle outcome — drives the FSM and is recorded in HANDOFF.
    pub outcome: Outcome,
}

/// Validate fields independently of disk context.
fn validate_handoff_fields(fm: &HandoffFrontmatter) -> std::result::Result<(), String> {
    if fm.topic.is_empty() {
        return Err("`topic` must not be empty".to_owned());
    }
    if fm.topic.chars().any(char::is_whitespace) {
        return Err("`topic` must not contain whitespace".to_owned());
    }
    if fm.next_decision.trim().is_empty() {
        return Err("`next_decision` must not be empty".to_owned());
    }
    Ok(())
}

/// Write the three per-cycle files atomically and chmod them read-only.
///
/// Sequence:
/// 1. Build [`HandoffFrontmatter`] from `args` and validate it.
/// 2. Render HANDOFF.md = `--- yaml ---` + a brief outcome-summary body.
/// 3. Render ARTIFACTS.md = a stable bullet list of artifact paths and
///    roadmap refs (consumed by `wkas log` and `wkas search-reports`).
/// 4. Read the worklog file from `args.worklog_file` and copy its bytes
///    verbatim into `<cycle_dir>/WORKLOG.md`.
/// 5. After every successful write, set the file to read-only
///    (`0o444` on Unix, `set_readonly(true)` on Windows). The chmod is
///    advisory — the immutability hash in Step 3 is the load-bearing
///    guard. Failures here are surfaced as I/O errors so the caller
///    knows the immutability hint did not stick.
///
/// `<cycle_dir>` must already exist (call [`create_cycle_dir`] first
/// during begin-cycle). This function does not create it; that
/// separation matches the begin-cycle / finish-cycle split in the
/// protocol.
///
/// # Errors
///
/// - [`CyclesError::InvalidHandoff`] when the frontmatter fails
///   validation.
/// - [`CyclesError::Yaml`] when serde_yaml refuses to serialise the
///   frontmatter (essentially impossible for the closed schema).
/// - [`CyclesError::Io`] for any I/O failure: missing cycle dir,
///   missing worklog file, write failure, chmod failure.
///
/// # Memory
///
/// Reads the worklog file fully into memory before writing it. WORKLOG
/// files are typically a few KiB of LLM reasoning trail; bounded
/// memory cost. The HANDOFF and ARTIFACTS files are produced by string
/// concatenation in-memory.
pub fn write_cycle_files(
    topic: &Topic,
    n: u32,
    args: FinishCycleArgs<'_>,
) -> CyclesResult<()> {
    let cycle_dir = cycle_dir_path(topic, n);
    if !cycle_dir.is_dir() {
        return Err(io_err(
            &cycle_dir,
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "cycle directory must exist before writing HANDOFF/ARTIFACTS/WORKLOG",
            ),
        ));
    }

    let fm = HandoffFrontmatter {
        cycle: n,
        topic: topic.slug.clone(),
        artifacts: args.artifacts.to_vec(),
        roadmap_refs: args.roadmap_refs.to_vec(),
        next_decision: args.next_decision.to_owned(),
        outcome: args.outcome,
    };
    validate_handoff_fields(&fm).map_err(|message| CyclesError::InvalidHandoff {
        path: cycle_dir.join("HANDOFF.md").display().to_string(),
        message,
    })?;

    // --- HANDOFF.md ---------------------------------------------------------
    let yaml = serde_yaml::to_string(&fm).map_err(|source| CyclesError::Yaml {
        path: cycle_dir.join("HANDOFF.md").display().to_string(),
        source,
    })?;
    let yaml_trimmed = yaml.trim_end_matches('\n');
    let body = render_handoff_body(&fm);
    let mut handoff = String::with_capacity(yaml_trimmed.len() + body.len() + 16);
    handoff.push_str("---\n");
    handoff.push_str(yaml_trimmed);
    handoff.push_str("\n---\n");
    handoff.push_str(&body);
    let handoff_path = cycle_dir.join("HANDOFF.md");
    write_then_readonly(&handoff_path, handoff.as_bytes())?;

    // --- ARTIFACTS.md -------------------------------------------------------
    let artifacts_md = render_artifacts(&fm);
    let artifacts_path = cycle_dir.join("ARTIFACTS.md");
    write_then_readonly(&artifacts_path, artifacts_md.as_bytes())?;

    // --- WORKLOG.md ---------------------------------------------------------
    let worklog_bytes = fs::read(args.worklog_file)
        .map_err(|source| io_err(args.worklog_file, source))?;
    let worklog_path = cycle_dir.join("WORKLOG.md");
    write_then_readonly(&worklog_path, &worklog_bytes)?;

    Ok(())
}

/// Render a brief HANDOFF.md body summarising the outcome. Kept
/// deliberately minimal; the YAML frontmatter is the structured record.
fn render_handoff_body(fm: &HandoffFrontmatter) -> String {
    let outcome_label = match fm.outcome {
        Outcome::Open => "open",
        Outcome::ProposedResolution => "proposed-resolution",
        Outcome::BlockedOnQuestions => "blocked-on-questions",
        Outcome::Escalated => "escalated",
    };
    format!(
        "# Cycle {cycle:03} HANDOFF\n\nOutcome: **{outcome_label}**\n\nNext decision: {next}\n",
        cycle = fm.cycle,
        next = fm.next_decision,
    )
}

/// Render ARTIFACTS.md from the frontmatter's `artifacts` and
/// `roadmap_refs` lists. Empty sections collapse to a single
/// "(none)" placeholder so downstream `wkas log` always sees a
/// well-formed structure.
fn render_artifacts(fm: &HandoffFrontmatter) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Cycle {n:03} ARTIFACTS\n\n", n = fm.cycle));
    out.push_str("## Artifacts\n\n");
    if fm.artifacts.is_empty() {
        out.push_str("(none)\n");
    } else {
        for path in &fm.artifacts {
            out.push_str(&format!("- {path}\n"));
        }
    }
    out.push_str("\n## Roadmap refs\n\n");
    if fm.roadmap_refs.is_empty() {
        out.push_str("(none)\n");
    } else {
        for path in &fm.roadmap_refs {
            out.push_str(&format!("- {path}\n"));
        }
    }
    out
}

/// Write `bytes` to `path` (overwriting), then mark the file read-only.
fn write_then_readonly(path: &Path, bytes: &[u8]) -> CyclesResult<()> {
    fs::write(path, bytes).map_err(|source| io_err(path, source))?;
    set_readonly(path)?;
    Ok(())
}

#[cfg(unix)]
fn set_readonly(path: &Path) -> CyclesResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut perms = fs::metadata(path)
        .map_err(|source| io_err(path, source))?
        .permissions();
    // CAST: 0o444 is a fixed POSIX file-mode constant (r--r--r--); not
    // arithmetic, so no truncation/lossless concerns.
    perms.set_mode(0o444);
    fs::set_permissions(path, perms).map_err(|source| io_err(path, source))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_readonly(path: &Path) -> CyclesResult<()> {
    let mut perms = fs::metadata(path)
        .map_err(|source| io_err(path, source))?
        .permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms).map_err(|source| io_err(path, source))?;
    Ok(())
}

/// Re-parse `path` as a HANDOFF.md frame (`---\n<yaml>\n---\n<body>`)
/// and return the typed frontmatter on success.
///
/// Used by `wkas log` to surface a HANDOFF without duplicating the
/// frame parser, and by tests to round-trip the writer.
///
/// # Errors
///
/// - [`CyclesError::Io`] if the file cannot be read.
/// - [`CyclesError::InvalidHandoff`] if the file lacks a leading
///   `---` fence, has no closing fence, or fails schema validation.
/// - [`CyclesError::Yaml`] if `serde_yaml` rejects the YAML block.
///
/// # Memory
///
/// Reads the entire file into memory. HANDOFF files are bounded by
/// editor-friendly sizes (few KiB); streaming parse is unnecessary.
pub fn validate_handoff(path: &Path) -> CyclesResult<HandoffFrontmatter> {
    let raw = fs::read_to_string(path).map_err(|source| io_err(path, source))?;
    let after_open = raw
        .strip_prefix("---\n")
        .or_else(|| raw.strip_prefix("---\r\n"))
        .ok_or_else(|| CyclesError::InvalidHandoff {
            path: path.display().to_string(),
            message: "missing YAML frontmatter: expected leading `---` fence".to_owned(),
        })?;
    let close_idx = find_closing_fence(after_open).ok_or_else(|| CyclesError::InvalidHandoff {
        path: path.display().to_string(),
        message: "unterminated YAML frontmatter: closing `---` fence not found".to_owned(),
    })?;
    // BORROW: yaml_src is a borrowed slice into `raw`; serde_yaml owns
    // any allocations it produces from it.
    let yaml_src = &after_open[..close_idx];
    let fm: HandoffFrontmatter = serde_yaml::from_str(yaml_src).map_err(|source| CyclesError::Yaml {
        path: path.display().to_string(),
        source,
    })?;
    validate_handoff_fields(&fm).map_err(|message| CyclesError::InvalidHandoff {
        path: path.display().to_string(),
        message,
    })?;
    Ok(fm)
}

/// Locate the next line consisting solely of `---` (LF or CRLF). Mirrors
/// `state::find_closing_fence` so HANDOFF and STATUS share frame semantics.
fn find_closing_fence(s: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in s.split_inclusive('\n') {
        let trimmed = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
        if trimmed == "---" {
            return Some(offset);
        }
        offset += line.len();
    }
    let tail = &s[offset..];
    if tail == "---" {
        return Some(offset);
    }
    None
}
