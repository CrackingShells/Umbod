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
//! Step 1 lives below. Step 2 adds the [`validate_topic`] /
//! [`validate_project`] aggregator and the [`report_human`] /
//! [`report_json`] renderers; Step 3 adds the constrained `--fix`.

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;

use crate::cycles::{self, CyclesError};
use crate::git_ops::worktree_path;
use crate::questions;
use crate::state;
use crate::topics::{enumerate_topics, Topic, TopicsError};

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

// ===========================================================================
// Step 2: aggregator + reports
// ===========================================================================

/// Aggregated check result for a single topic.
///
/// `checks_run` counts how many primitive checks executed for this
/// topic — useful for the human-readable summary line ("3 of 7 checks
/// flagged a violation"). The count is incremented for every primitive
/// the aggregator dispatches, regardless of whether it returned `Ok`
/// or `Err`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    /// Topic slug under `__threads__/`. For the synthetic
    /// "topic-missing-status" report (STATUS.md unparseable), this is
    /// the directory name observed during enumeration.
    pub topic: String,
    /// Every violation the per-check primitives surfaced for this
    /// topic, in the order the checks ran.
    pub violations: Vec<Violation>,
    /// Number of primitive checks executed (always 7 in the current
    /// taxonomy: status, questions, orphan, branch, cycle-immutability,
    /// intent, pi-files).
    pub checks_run: u32,
}

impl ValidationReport {
    /// `true` iff zero violations were recorded.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Errors raised by [`validate_project`] when the topic enumeration
/// itself fails (e.g. `__threads__/` is missing).
// EXHAUSTIVE: enumeration failure is the only project-level error.
// Per-topic failures are recorded inside [`ValidationReport`] rather
// than bubbled out, so the aggregator never needs to short-circuit on
// a single broken topic.
#[derive(Debug, thiserror::Error)]
pub enum ValidateError {
    /// `__threads__/` is absent or unreadable.
    #[error("topic enumeration failed: {0}")]
    Enumerate(#[from] TopicsError),
    /// I/O failure walking `__threads__/` for the lenient enumerator.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}

/// Result alias for [`validate_project`].
pub type ValidateResult<T> = std::result::Result<T, ValidateError>;

/// Run every primitive check on `topic` and collect violations.
///
/// Order of checks (also the order entries appear in the returned
/// report's `violations` vec when more than one fails):
/// 1. [`check_status_schema`]
/// 2. [`check_questions_format`]
/// 3. [`check_intent_present`]
/// 4. [`check_pi_files_present`]
/// 5. [`check_branch_alignment`]
/// 6. [`check_orphan_cycles`]
/// 7. [`check_cycle_immutability`]
///
/// `project_root` is the path that contains `__threads__/` and (in
/// production) `.wkas/worktrees/<slug>/`; checks 5–7 use it.
#[must_use]
pub fn validate_topic(
    topic: &Topic,
    repo: &Repository,
    project_root: &Path,
) -> ValidationReport {
    let mut violations: Vec<Violation> = Vec::new();
    let mut checks_run: u32 = 0;

    let mut run = |result: Result<(), Vec<Violation>>, count: &mut u32| {
        *count = count.saturating_add(1);
        if let Err(mut v) = result {
            violations.append(&mut v);
        }
    };

    run(check_status_schema(topic), &mut checks_run);
    run(check_questions_format(topic), &mut checks_run);
    run(check_intent_present(topic), &mut checks_run);
    run(check_pi_files_present(topic), &mut checks_run);
    run(
        check_branch_alignment(topic, project_root),
        &mut checks_run,
    );
    run(check_orphan_cycles(topic, repo), &mut checks_run);
    run(check_cycle_immutability(topic, repo), &mut checks_run);

    ValidationReport {
        topic: topic.slug.clone(),
        violations,
        checks_run,
    }
}

/// Walk `<project_root>/__threads__/*/` and return one
/// [`ValidationReport`] per topic.
///
/// Uses the strict [`enumerate_topics`] when STATUS.md parses cleanly
/// for every topic. When it does not, the function falls back to a
/// lenient depth-1 walk that emits a [`ViolationCode::StatusFrontmatterSchema`]
/// report for the broken topic and continues — `validate` must not
/// short-circuit on the first malformed STATUS, otherwise a corrupt
/// topic could mask drift in unrelated topics.
///
/// The repository is opened from `project_root` via [`Repository::discover`]
/// so the call works whether `project_root` is the repo root or a
/// subdirectory of it.
///
/// # Errors
///
/// - [`ValidateError::Enumerate`] when `__threads__/` is missing or
///   unreadable in a way the lenient walker cannot recover from.
/// - [`ValidateError::Io`] for raw I/O failures during the lenient
///   walk fallback.
pub fn validate_project(project_root: &Path) -> ValidateResult<Vec<ValidationReport>> {
    let repo = Repository::discover(project_root).map_err(|err| ValidateError::Io {
        path: project_root.display().to_string(),
        source: std::io::Error::new(std::io::ErrorKind::NotFound, err.to_string()),
    })?;

    match enumerate_topics(project_root) {
        Ok(topics) => Ok(topics
            .iter()
            .map(|t| validate_topic(t, &repo, project_root))
            .collect()),
        Err(TopicsError::ThreadsRootMissing { project_root: p }) => {
            Err(ValidateError::Enumerate(TopicsError::ThreadsRootMissing {
                project_root: p,
            }))
        }
        // STATUS parse failed for at least one topic → fall back to
        // lenient walk and record per-topic violations.
        Err(TopicsError::StatusParse(_) | TopicsError::Io { .. }) => {
            lenient_validate(&repo, project_root)
        }
    }
}

/// Lenient project walker for the case where strict
/// [`enumerate_topics`] failed.
///
/// Per topic directory:
/// 1. Try [`state::parse_status`]; on failure emit a single
///    `StatusFrontmatterSchema` report and skip downstream checks
///    (they would all spuriously fail on a half-built `Topic`).
/// 2. On success, build a [`Topic`] manually (mirroring
///    [`enumerate_topics`]'s field assignment) and run the full
///    [`validate_topic`].
fn lenient_validate(
    repo: &Repository,
    project_root: &Path,
) -> ValidateResult<Vec<ValidationReport>> {
    let threads_root = project_root.join("__threads__");
    let entries = fs::read_dir(&threads_root).map_err(|source| ValidateError::Io {
        path: threads_root.display().to_string(),
        source,
    })?;
    let mut slugs: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| ValidateError::Io {
            path: threads_root.display().to_string(),
            source,
        })?;
        let file_type = entry.file_type().map_err(|source| ValidateError::Io {
            path: entry.path().display().to_string(),
            source,
        })?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        // BORROW: `name` is owned by the iterator; we copy it into a
        // String once here.
        let Some(s) = name.to_str() else { continue };
        if s.starts_with('.') {
            continue;
        }
        slugs.push((s.to_owned(), entry.path()));
    }
    slugs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out: Vec<ValidationReport> = Vec::with_capacity(slugs.len());
    for (slug, root) in slugs {
        let status_path = root.join("STATUS.md");
        match state::parse_status(&status_path) {
            Ok((status, _body)) => {
                let topic = Topic {
                    slug: slug.clone(),
                    intent_path: root.join("INTENT.md"),
                    inbox_path: root.join("INBOX.md"),
                    questions_path: root.join("QUESTIONS.md"),
                    status_path,
                    cycles_dir: root.join("cycles"),
                    root,
                    status,
                };
                out.push(validate_topic(&topic, repo, project_root));
            }
            Err(err) => {
                // STATUS unparseable: emit one synthetic report. We use
                // 1 for `checks_run` because exactly one primitive
                // (status_schema) effectively ran and failed.
                let violation = Violation::whole_file(
                    status_path,
                    ViolationCode::StatusFrontmatterSchema,
                    err.to_string(),
                );
                out.push(ValidationReport {
                    topic: slug,
                    violations: vec![violation],
                    checks_run: 1,
                });
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Renderers
// ---------------------------------------------------------------------------

/// Render `reports` as a plain ASCII summary.
///
/// One section per topic. Clean topics render as a single-line `OK`
/// entry; topics with violations expand each entry as
/// `  <code>: <file>: <message>` (indented for grep-friendly scan).
/// The trailing line is a project-level totals summary.
///
/// **No color, no Unicode symbols.** A later `cmd_ux_polish` leaf adds
/// styling on top of the returned string; this module produces the
/// stable plain text the styler decorates so downstream tooling (CI,
/// pipelines) can rely on the textual shape.
#[must_use]
pub fn report_human(reports: &[ValidationReport]) -> String {
    let mut out = String::new();
    let mut total_violations: usize = 0;
    for report in reports {
        if report.is_clean() {
            out.push_str(&format!(
                "OK    {topic} ({checks} checks)\n",
                topic = report.topic,
                checks = report.checks_run,
            ));
        } else {
            total_violations = total_violations.saturating_add(report.violations.len());
            out.push_str(&format!(
                "FAIL  {topic} ({n} violation(s) across {checks} checks)\n",
                topic = report.topic,
                n = report.violations.len(),
                checks = report.checks_run,
            ));
            for v in &report.violations {
                let line_part = match v.line {
                    Some(l) => format!(":{l}"),
                    None => String::new(),
                };
                out.push_str(&format!(
                    "  {code}: {file}{line}: {msg}\n",
                    code = v.code.as_str(),
                    file = v.file.display(),
                    line = line_part,
                    msg = v.message,
                ));
            }
        }
    }
    out.push_str(&format!(
        "summary: {topics} topic(s), {viols} violation(s)\n",
        topics = reports.len(),
        viols = total_violations,
    ));
    out
}

/// Render `reports` as a JSON document.
///
/// Schema (one object per report, top-level array):
///
/// ```json
/// [
///   {
///     "topic": "alpha",
///     "checks_run": 7,
///     "violations": [
///       {
///         "code": "missing-pi-file",
///         "file": "/path/to/INBOX.md",
///         "line": null,
///         "message": "INBOX.md is missing; will be recreated by `wkas validate --fix`"
///       }
///     ]
///   }
/// ]
/// ```
///
/// Field order is fixed by the `serde_json::json!` macro at the call
/// site. `line` serialises as `null` when absent.
///
/// # Errors
///
/// Emits a fall-back string `[]` if `serde_json` ever fails to
/// serialize (impossible for the closed schema below; the conditional
/// is defensive). Production callers can [`unwrap`] the success path.
#[must_use]
pub fn report_json(reports: &[ValidationReport]) -> String {
    let payload: Vec<serde_json::Value> = reports
        .iter()
        .map(|r| {
            let viols: Vec<serde_json::Value> = r
                .violations
                .iter()
                .map(|v| {
                    serde_json::json!({
                        "code": v.code.as_str(),
                        "file": v.file.display().to_string(),
                        "line": v.line,
                        "message": v.message,
                    })
                })
                .collect();
            serde_json::json!({
                "topic": r.topic,
                "checks_run": r.checks_run,
                "violations": viols,
            })
        })
        .collect();
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "[]".to_owned())
}
