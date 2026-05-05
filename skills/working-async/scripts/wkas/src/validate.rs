//! Schema-level validation and narrow `--fix` repair surface.
//!
//! Powers `wkas validate` and the pre-commit hook installed by `wkas
//! init`. This module is the convergence point for every per-topic
//! invariant the design plan (R01) requires:
//!
//! - STATUS.md frontmatter schema correctness — delegated to
//!   [`crate::state::parse_status`].
//! - QUESTIONS.md format parseability — delegated to
//!   [`crate::questions::parse_questions`].
//! - No orphan cycle directory (a `cycle-NNN/` on disk whose
//!   `cycle/<slug>/<NNN>` lightweight tag is missing) — delegated to
//!   [`crate::cycles::detect_orphan_cycle`].
//! - Worktree branch alignment — best-effort check that the current
//!   branch in the topic's per-topic worktree is `topic/<slug>`.
//! - Cycle-dir immutability — delegated to
//!   [`crate::cycles::check_cycle_immutability`] for every finalized
//!   cycle.
//! - Required PI files present (INTENT.md, INBOX.md, QUESTIONS.md). The
//!   loud one is INTENT.md — the protocol forbids auto-creating a brief
//!   on the PI's behalf.
//!
//! The `--fix` design contract is **intentionally narrow** (R01 §"--fix
//! is intentionally narrow"): only schema-level repairs that re-emit
//! safe defaults or recreate empty files are auto-applied. Semantic
//! content (a corrupt `state` enum value, an ambiguous question) is
//! reported, never guessed.
//!
//! Step 1 lives below. Steps 2 and 3 (aggregator / `--fix`) extend
//! this file in subsequent commits.

use std::path::{Path, PathBuf};

use git2::Repository;

use crate::cycles::{self, CyclesError};
use crate::git_ops::worktree_path;
use crate::questions;
use crate::state;
use crate::topics::Topic;

// ===========================================================================
// Step 1: types and per-invariant primitives
// ===========================================================================

/// Closed taxonomy of validation failures the `wkas validate` surface
/// can emit.
///
/// Each variant maps one-to-one to an invariant in R01 §"Validation".
/// Adding a variant is a protocol-visible change because the pre-commit
/// hook treats every code as a hard fail until it is explicitly
/// classified as auto-fixable in [`fix_violations`] (Step 3).
// EXHAUSTIVE: the validation taxonomy is closed by design. Any new
// invariant requires a new code, a new check function, and a decision
// in `fix_violations` about whether the code is auto-repairable —
// callers must therefore match exhaustively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViolationCode {
    /// STATUS.md frontmatter failed schema validation (missing field,
    /// unparseable YAML, invalid `state` enum value, …).
    StatusFrontmatterSchema,
    /// QUESTIONS.md violates the standardized format (missing
    /// `*answer:*` block, duplicate Q-ID, malformed Q-NNN header, …).
    QuestionsMalformed,
    /// `cycles/cycle-NNN/` exists on disk but the matching
    /// `cycle/<slug>/<NNN>` tag is missing — `finish-cycle` was
    /// interrupted between writing artifacts and stamping the tag.
    OrphanCycleDir,
    /// Current branch in the topic's worktree is not `topic/<slug>`.
    BranchMisaligned,
    /// A finalized cycle directory's contents drifted from the digest
    /// stored at `refs/wkas/cycle-hashes/<slug>/<NNN>`.
    CycleDirHashDrift,
    /// A required PI-owned file (INBOX.md or QUESTIONS.md) is missing.
    /// INTENT.md is intentionally split out as [`Self::IntentMissing`]
    /// so the auto-fixer can recreate the safe-to-recreate files
    /// without ever ghost-writing a missing brief.
    MissingPiFile,
    /// INTENT.md is absent or empty. Never auto-fixed: the PI authors
    /// the brief, the LLM never invents one.
    IntentMissing,
}

impl ViolationCode {
    /// Stable lowercase-kebab string label, suitable for JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StatusFrontmatterSchema => "status-frontmatter-schema",
            Self::QuestionsMalformed => "questions-malformed",
            Self::OrphanCycleDir => "orphan-cycle-dir",
            Self::BranchMisaligned => "branch-misaligned",
            Self::CycleDirHashDrift => "cycle-dir-hash-drift",
            Self::MissingPiFile => "missing-pi-file",
            Self::IntentMissing => "intent-missing",
        }
    }
}

/// One validation failure: a (file, optional line, classified code,
/// human-readable message) tuple.
///
/// `line` is `None` when the failure is whole-file (e.g. missing file)
/// or when the underlying parser does not surface a line — most checks
/// in this module fall into the latter bucket because the existing
/// parsers (state, questions) report errors with file-level granularity
/// only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// File the violation applies to. Absolute path when the check
    /// runs through a [`Topic`] (paths are precomputed there); the
    /// topic root itself is used for whole-topic failures (orphan
    /// cycle, branch misalignment).
    pub file: PathBuf,
    /// 1-based line number when the parser surfaces one, else `None`.
    pub line: Option<u32>,
    /// Classified failure code.
    pub code: ViolationCode,
    /// Human-readable diagnostic. Prefixed implicitly by the code in
    /// the human-readable report; callers can render the raw message
    /// as-is.
    pub message: String,
}

impl Violation {
    /// Convenience constructor for whole-file violations.
    #[must_use]
    fn whole_file(file: PathBuf, code: ViolationCode, message: String) -> Self {
        Self {
            file,
            line: None,
            code,
            message,
        }
    }
}

// ---------------------------------------------------------------------------
// Per-invariant checks
// ---------------------------------------------------------------------------

/// Validate STATUS.md frontmatter for `topic`.
///
/// Re-runs [`state::parse_status`] on `topic.status_path` and converts
/// any [`state::StatusError`] into a [`ViolationCode::StatusFrontmatterSchema`]
/// violation. The check is strict: missing file, malformed YAML, and
/// schema invariants (empty topic, `stall_threshold == 0`, …) all
/// surface here.
///
/// On success returns `Ok(())` with no allocation.
///
/// # Errors
///
/// Returns `Err(Vec<Violation>)` containing exactly one entry when
/// STATUS.md fails to parse or validate. The `Vec` shape is preserved
/// for symmetry with the multi-violation checks ([`check_questions_format`])
/// so the aggregator (Step 2) can extend without a per-call branch.
pub fn check_status_schema(topic: &Topic) -> Result<(), Vec<Violation>> {
    match state::parse_status(&topic.status_path) {
        Ok(_) => Ok(()),
        Err(err) => Err(vec![Violation::whole_file(
            topic.status_path.clone(),
            ViolationCode::StatusFrontmatterSchema,
            err.to_string(),
        )]),
    }
}

/// Validate QUESTIONS.md format for `topic`.
///
/// Delegates to [`questions::parse_questions`] and translates any
/// [`questions::QuestionsError`] into a single
/// [`ViolationCode::QuestionsMalformed`] violation. A missing
/// QUESTIONS.md is **not** a failure here — the parser silently treats
/// `NotFound` as an empty list, matching the file-level check in
/// [`check_pi_files_present`].
///
/// # Errors
///
/// Returns `Err(Vec<Violation>)` with one entry when the parser
/// rejects the file (malformed Q-ID, missing prompt, missing
/// `*answer:*`, duplicate ID, or non-`NotFound` I/O failure).
pub fn check_questions_format(topic: &Topic) -> Result<(), Vec<Violation>> {
    match questions::parse_questions(&topic.questions_path) {
        Ok(_) => Ok(()),
        Err(err) => Err(vec![Violation::whole_file(
            topic.questions_path.clone(),
            ViolationCode::QuestionsMalformed,
            err.to_string(),
        )]),
    }
}

/// Detect an orphan cycle directory for `topic` against `repo`.
///
/// Wraps [`cycles::detect_orphan_cycle`] and surfaces the orphan as a
/// [`ViolationCode::OrphanCycleDir`] violation pointing at
/// `cycles/cycle-NNN/`.
///
/// # Errors
///
/// Returns a single [`Violation`] vec when the latest on-disk cycle
/// lacks its `cycle/<slug>/<N>` tag, **or** when the underlying
/// detector raises a [`cycles::CyclesError`] (which itself indicates
/// the integrity check could not run — surfaced as the same violation
/// so the report stays actionable).
pub fn check_orphan_cycles(topic: &Topic, repo: &Repository) -> Result<(), Vec<Violation>> {
    match cycles::detect_orphan_cycle(topic, repo) {
        Ok(None) => Ok(()),
        Ok(Some(n)) => {
            let cycle_dir = cycles::cycle_dir_path(topic, n);
            Err(vec![Violation::whole_file(
                cycle_dir,
                ViolationCode::OrphanCycleDir,
                format!(
                    "cycle-{n:03} on disk has no `cycle/{slug}/{n:03}` tag — \
                     `wkas finish-cycle` was interrupted; run `wkas abort-cycle` to recover",
                    slug = topic.slug,
                ),
            )])
        }
        Err(err) => Err(vec![Violation::whole_file(
            topic.cycles_dir.clone(),
            ViolationCode::OrphanCycleDir,
            format!("orphan-cycle detector failed: {err}"),
        )]),
    }
}

/// Best-effort branch alignment check.
///
/// In production each active topic gets a per-topic worktree at
/// `<project_root>/.wkas/worktrees/<slug>/` (R01 §"Worktree-per-active
/// -topic"). This check opens that worktree as a `Repository`, reads
/// its `HEAD`, and verifies the symbolic ref equals
/// `refs/heads/topic/<slug>`. Any mismatch yields a
/// [`ViolationCode::BranchMisaligned`] violation.
///
/// **Best effort.** When the worktree directory does not yet exist
/// (`wkas init` in progress, fresh clone) or the worktree's `HEAD`
/// cannot be peeled, the check returns `Ok(())`. Reporting a missing
/// worktree as a violation here would generate noise on every fresh
/// project; the check is only load-bearing once the topic is in active
/// use.
///
/// # Errors
///
/// Returns a single-element `Vec<Violation>` when the worktree exists
/// and its `HEAD` resolves to a branch other than `topic/<slug>`.
pub fn check_branch_alignment(
    topic: &Topic,
    project_root: &Path,
) -> Result<(), Vec<Violation>> {
    let wt_path = worktree_path(project_root, &topic.slug);
    if !wt_path.is_dir() {
        // Init in progress or topic has no worktree yet: skip.
        // EXPLICIT: deliberate no-op — the design states best-effort.
        return Ok(());
    }
    let wt_repo = match Repository::open(&wt_path) {
        Ok(r) => r,
        // EXPLICIT: opening the worktree may fail because git2 cannot
        // discern a freshly-created directory; treat as "skip" rather
        // than violation, matching the `is_dir` guard above.
        Err(_) => return Ok(()),
    };
    let head = match wt_repo.head() {
        Ok(h) => h,
        Err(_) => return Ok(()),
    };
    // BORROW: `shorthand` returns a borrowed view of the ref name; we
    // only compare it to the expected string and never retain the
    // borrow.
    let actual = head.shorthand().unwrap_or("<detached>").to_owned();
    let expected = format!("topic/{}", topic.slug);
    if actual == expected {
        Ok(())
    } else {
        Err(vec![Violation::whole_file(
            wt_path,
            ViolationCode::BranchMisaligned,
            format!(
                "worktree HEAD is `{actual}` but expected `{expected}`; \
                 run `git -C <worktree> checkout {expected}` to realign"
            ),
        )])
    }
}

/// Verify cycle-dir immutability for every finalized cycle of `topic`.
///
/// Iterates `cycle/<slug>/*` tags via [`crate::git_ops::list_cycle_tags`]
/// and calls [`cycles::check_cycle_immutability`] for each tagged
/// cycle. A finalized cycle whose stored hash is missing or whose
/// recomputed digest differs surfaces as
/// [`ViolationCode::CycleDirHashDrift`].
///
/// On-disk cycles that are *not* tagged (orphans) are intentionally
/// skipped here — that case is covered by [`check_orphan_cycles`].
///
/// # Errors
///
/// Aggregates one violation per drifted cycle. A failure to list cycle
/// tags itself surfaces as a single violation pointing at
/// `topic.cycles_dir` so the report stays actionable.
pub fn check_cycle_immutability(
    topic: &Topic,
    repo: &Repository,
) -> Result<(), Vec<Violation>> {
    let tags = match crate::git_ops::list_cycle_tags(repo, &topic.slug) {
        Ok(t) => t,
        Err(err) => {
            return Err(vec![Violation::whole_file(
                topic.cycles_dir.clone(),
                ViolationCode::CycleDirHashDrift,
                format!("could not enumerate cycle tags: {err}"),
            )]);
        }
    };
    let mut out: Vec<Violation> = Vec::new();
    for (n, _oid) in tags {
        match cycles::check_cycle_immutability(topic, repo, n) {
            Ok(()) => {}
            Err(CyclesError::ImmutabilityDrift { path, message }) => {
                out.push(Violation::whole_file(
                    PathBuf::from(path),
                    ViolationCode::CycleDirHashDrift,
                    message,
                ));
            }
            Err(err) => {
                out.push(Violation::whole_file(
                    cycles::cycle_dir_path(topic, n),
                    ViolationCode::CycleDirHashDrift,
                    format!("immutability check failed: {err}"),
                ));
            }
        }
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// Verify INTENT.md is present and non-empty.
///
/// INTENT.md is the PI-authored brief. The protocol explicitly forbids
/// the auto-fixer from inventing one — a missing INTENT signals the
/// project was not initialised properly and the PI must intervene.
///
/// # Errors
///
/// Returns a single [`ViolationCode::IntentMissing`] violation when
/// INTENT.md is absent or its trimmed content is empty.
pub fn check_intent_present(topic: &Topic) -> Result<(), Vec<Violation>> {
    match std::fs::read_to_string(&topic.intent_path) {
        Ok(content) if content.trim().is_empty() => Err(vec![Violation::whole_file(
            topic.intent_path.clone(),
            ViolationCode::IntentMissing,
            "INTENT.md exists but is empty; the PI must author the brief".to_owned(),
        )]),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(vec![Violation::whole_file(
                topic.intent_path.clone(),
                ViolationCode::IntentMissing,
                "INTENT.md is missing; the PI must author the brief".to_owned(),
            )])
        }
        Err(err) => Err(vec![Violation::whole_file(
            topic.intent_path.clone(),
            ViolationCode::IntentMissing,
            format!("INTENT.md unreadable: {err}"),
        )]),
    }
}

/// Verify INBOX.md and QUESTIONS.md exist (empty is fine).
///
/// These files are auto-fixable: a missing INBOX.md or QUESTIONS.md
/// surfaces as [`ViolationCode::MissingPiFile`] which the Step 3
/// fixer recreates with the canonical header. INTENT.md is excluded
/// here (see [`check_intent_present`]).
///
/// # Errors
///
/// Returns a violation per missing file. STATUS.md is *not* checked
/// here — its absence falls under [`check_status_schema`] (which
/// surfaces an `Io` error from the parser).
pub fn check_pi_files_present(topic: &Topic) -> Result<(), Vec<Violation>> {
    let mut out: Vec<Violation> = Vec::new();
    for (path, label) in [
        (&topic.inbox_path, "INBOX.md"),
        (&topic.questions_path, "QUESTIONS.md"),
    ] {
        if !path.exists() {
            out.push(Violation::whole_file(
                path.clone(),
                ViolationCode::MissingPiFile,
                format!("{label} is missing; will be recreated by `wkas validate --fix`"),
            ));
        }
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}
