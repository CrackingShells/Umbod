//! Schema-level validation: the read-only detector behind `umbod validate`.
//!
//! Powers `umbod validate` and the pre-commit hook installed by `umbod
//! init`. Every check answers "is the project well-formed?" and only
//! reports:
//!
//! - STATUS.md frontmatter schema correctness — delegated to
//!   [`crate::state::parse_status`].
//! - QUESTIONS.md format parseability — delegated to
//!   [`crate::questions::parse_questions`] — and agreement between a
//!   question's struck header and its `*dismissed:*` tombstone.
//! - Cycle-dir immutability — delegated to
//!   [`crate::cycles::check_cycle_immutability`] for every finalized
//!   cycle.
//! - STATUS.md `topic` equal to its `__threads__/<slug>/` folder name.
//! - Required PI files present (INTENT.md, INBOX.md, QUESTIONS.md).
//! - No leftover merge-conflict marker trio in STATUS.md (body), INTENT.md,
//!   INBOX.md or QUESTIONS.md.
//! - Staged paths under a tagged cycle directory, and staged INTENT.md
//!   edits on a `topic/*` branch (index-level checks for the hook).
//!
//! Branch alignment used to be a seventh invariant here, but it is the
//! only role-sensitive check ("are you running from the right cwd?")
//! and misfired on every legitimate PI commit from `main`. It was
//! relocated to [`crate::commands::llm::begin_cycle::run_begin_cycle`]
//! as a precondition — the moment the agent declares intent to write
//! cycle artifacts.
//!
//! The orphan-cycle predicate ([`crate::cycles::detect_orphan_cycle`])
//! is not a validate check: it is consumed by
//! [`crate::commands::llm::begin_cycle::run_begin_cycle`] on its
//! refuse-on-orphan path and by [`crate::commands::pi::status`] as a
//! one-line advisory. The *pre-commit hook* never fires it, because an
//! in-progress `cycle-NNN/` directory is structurally untagged until
//! `finish-cycle` stamps it — treating that legitimate working state as
//! a violation would force `--no-verify` on every mid-cycle commit.
//!
//! Every check here only detects. Nothing in this module writes a
//! project file; a violation is reported as a fact about a file and
//! left for the PI to resolve.
//!
//! Step 1 holds the per-invariant primitives; Step 2 adds the
//! [`validate_topic`] / [`validate_project`] aggregator. Human/LLM
//! rendering is handled by the view types in `commands::pi::validate`
//! via the shared `Document`->renderer pipeline.

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;

use crate::cycles::{self, CyclesError};
use crate::questions;
use crate::state;
use crate::topics::{enumerate_topics, Topic, TopicsError};

// `git2::Repository` is still imported above and used by the
// orphan-cycle / cycle-immutability primitives; the branch-alignment
// check that previously consumed it directly was relocated to
// `commands::llm::begin_cycle::run_begin_cycle`.

// ===========================================================================
// Step 1: types and per-invariant primitives
// ===========================================================================

/// Closed taxonomy of validation failures the `umbod validate` surface
/// can emit.
///
/// Each variant maps one-to-one to an invariant in R01 §"Validation".
/// Adding a variant is a protocol-visible change because the pre-commit
/// hook treats every code as a hard fail.
// EXHAUSTIVE: the validation taxonomy is closed by design. Any new
// invariant requires a new code and a new check function — callers
// must therefore match exhaustively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViolationCode {
    /// STATUS.md frontmatter failed schema validation (missing field,
    /// unparseable YAML, invalid `state` enum value, …).
    StatusFrontmatterSchema,
    /// QUESTIONS.md violates the standardized format (missing
    /// `*answer:*` block, duplicate Q-ID, malformed Q-NNN header, …).
    QuestionsMalformed,
    /// A finalized cycle directory's contents drifted from the digest
    /// stored at `refs/umbod/cycle-hashes/<slug>/<NNN>`.
    CycleDirHashDrift,
    /// A required PI-owned file (INBOX.md or QUESTIONS.md) is missing.
    /// INTENT.md is split out as [`Self::IntentMissing`] because the
    /// brief is authored by the PI, never synthesised.
    MissingPiFile,
    /// INTENT.md is absent or empty.
    IntentMissing,
    /// A path under a *tagged* cycle directory
    /// (`__threads__/<slug>/cycles/cycle-NNN/`) is present in the git
    /// index at commit time. Tagged cycles are immutable by protocol;
    /// any staged modification or addition under them must be rejected
    /// before the commit lands, not detected as drift afterwards. The
    /// post-hoc digest check ([`ViolationCode::CycleDirHashDrift`])
    /// remains for tampering-between-commits coverage; this code
    /// catches the staging-time path.
    TaggedCycleStaged,
    /// `__threads__/<slug>/INTENT.md` is staged on a `topic/*` branch.
    /// INTENT is PI-write-only per the role asymmetry (`folder-spec.md`
    /// §2). A direct edit from a worker branch would silently overwrite
    /// the brief and corrupt the resolution-shaped signal trail.
    IntentWriteOnTopic,
    /// A question's `~~…~~` header strike and its `*dismissed:*`
    /// tombstone disagree: either the header is struck with no
    /// tombstone underneath, or a tombstone is present with no struck
    /// header. See [`check_question_strike_drift`].
    QuestionStrikeDrift,
    /// STATUS.md frontmatter `topic` differs from the name of the
    /// `__threads__/<slug>/` folder that holds it. See
    /// [`check_status_topic_matches_folder`].
    StatusTopicMismatch,
    /// A `<<<<<<< ` / `=======` / `>>>>>>> ` merge-conflict marker trio
    /// is left in STATUS.md (body), INTENT.md, INBOX.md or QUESTIONS.md.
    /// See [`check_conflict_markers`].
    ConflictMarkers,
}

impl ViolationCode {
    /// Stable lowercase-kebab string label, suitable for JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StatusFrontmatterSchema => "status-frontmatter-schema",
            Self::QuestionsMalformed => "questions-malformed",
            Self::CycleDirHashDrift => "cycle-dir-hash-drift",
            Self::MissingPiFile => "missing-pi-file",
            Self::IntentMissing => "intent-missing",
            Self::TaggedCycleStaged => "tagged-cycle-staged",
            Self::IntentWriteOnTopic => "intent-write-on-topic",
            Self::QuestionStrikeDrift => "question-strike-drift",
            Self::StatusTopicMismatch => "status-topic-mismatch",
            Self::ConflictMarkers => "conflict-markers",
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
    /// cycle).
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

/// Verify STATUS.md's `topic` equals the folder name (`topic.slug`).
///
/// [`state::StatusFrontmatter`] validation is context-free (it cannot
/// know which folder the file sits in), so the comparison lives here.
/// STATUS.md is re-parsed from `topic.status_path` rather than read off
/// `topic.status`, so the check sees the file as it is now on both the
/// strict and the lenient aggregator path. A STATUS.md that fails to
/// parse is not re-diagnosed: [`check_status_schema`] reports it.
///
/// # Errors
///
/// Returns a single [`ViolationCode::StatusTopicMismatch`] violation
/// when the parsed `topic` differs from `topic.slug`.
pub fn check_status_topic_matches_folder(topic: &Topic) -> Result<(), Vec<Violation>> {
    let Ok((status, _body)) = state::parse_status(&topic.status_path) else {
        return Ok(());
    };
    if status.topic == topic.slug {
        return Ok(());
    }
    Err(vec![Violation::whole_file(
        topic.status_path.clone(),
        ViolationCode::StatusTopicMismatch,
        format!(
            "STATUS.md `topic` is `{declared}` but its folder is `{slug}`",
            declared = status.topic,
            slug = topic.slug,
        ),
    )])
}

/// An opening or closing code-fence run on one line: its character
/// (`` ` `` or `~`), its length, and the text after the run.
struct FenceRun<'a> {
    ch: char,
    len: usize,
    rest: &'a str,
}

/// Parse `line` as a fence run: up to three leading spaces, then three
/// or more identical backticks or tildes.
fn fence_run(line: &str) -> Option<FenceRun<'_>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    // BORROW: both fence characters are ASCII, so the run's char count
    // is also its byte length and slices the line at a char boundary.
    let len = trimmed.chars().take_while(|c| *c == ch).count();
    if len < 3 {
        return None;
    }
    Some(FenceRun {
        ch,
        len,
        rest: &trimmed[len..],
    })
}

/// Line numbers (1-based, relative to `text`) of every complete
/// conflict-marker trio in `text`: a line starting `<<<<<<< `, then a
/// line that is exactly `=======`, then a line starting `>>>>>>> `, in
/// that order. Lines inside fenced code blocks are skipped (a fence
/// closes on a run of the same character at least as long as the
/// opener, and an unclosed fence runs to the end of the text). A lone
/// `=======` is a setext heading underline and never matches on its
/// own.
fn conflict_trios(text: &str) -> Vec<(usize, usize, usize)> {
    let mut trios = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut open: Option<usize> = None;
    let mut mid: Option<usize> = None;
    for (idx, line) in text.lines().enumerate() {
        let line_no = idx + 1;
        if let Some((ch, len)) = fence {
            if let Some(run) = fence_run(line) {
                if run.ch == ch && run.len >= len && run.rest.trim().is_empty() {
                    fence = None;
                }
            }
            continue;
        }
        if let Some(run) = fence_run(line) {
            // A backtick fence's info string may not contain a backtick
            // (that is inline code, not a fence).
            if run.ch == '~' || !run.rest.contains('`') {
                fence = Some((run.ch, run.len));
                continue;
            }
        }
        if line.starts_with("<<<<<<< ") {
            open = Some(line_no);
            mid = None;
        } else if line == "=======" {
            if open.is_some() && mid.is_none() {
                mid = Some(line_no);
            }
        } else if line.starts_with(">>>>>>> ") {
            if let (Some(o), Some(m)) = (open, mid) {
                trios.push((o, m, line_no));
                open = None;
                mid = None;
            }
        }
    }
    trios
}

/// Detect leftover merge-conflict markers in STATUS.md (body only),
/// INTENT.md, INBOX.md and QUESTIONS.md of `topic`.
///
/// One violation per file that holds at least one complete marker trio
/// (see [`conflict_trios`] for the matching rules); its `line` is the
/// first opener's line in the file. STATUS.md is scanned below the
/// closing frontmatter fence only: a marker inside the YAML makes the
/// frontmatter unparseable, which [`check_status_schema`] reports under
/// its own code. A file that is missing or not valid UTF-8 is skipped
/// here — [`check_pi_files_present`], [`check_intent_present`] and the
/// parsers report that.
///
/// # Errors
///
/// Returns one [`ViolationCode::ConflictMarkers`] violation per
/// affected file.
pub fn check_conflict_markers(topic: &Topic) -> Result<(), Vec<Violation>> {
    let mut out: Vec<Violation> = Vec::new();

    // STATUS.md: scan the body, remembering how many file lines the
    // frontmatter occupies so reported lines are file-relative.
    let status_scan = match (
        state::parse_status(&topic.status_path),
        fs::read_to_string(&topic.status_path),
    ) {
        (Ok((_fm, body)), Ok(raw)) => {
            let body_start = raw.len().saturating_sub(body.len());
            let lines_before = raw
                .get(..body_start)
                .map_or(0, |head| head.matches('\n').count());
            Some((body, lines_before))
        }
        _ => None,
    };
    if let Some((body, lines_before)) = status_scan {
        push_conflict_violation(&mut out, &topic.status_path, &body, lines_before);
    }

    for path in [&topic.intent_path, &topic.inbox_path, &topic.questions_path] {
        if let Ok(raw) = fs::read_to_string(path) {
            push_conflict_violation(&mut out, path, &raw, 0);
        }
    }

    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// Scan `text` and, when it holds a conflict-marker trio, push one
/// violation for `path`. `line_offset` is the number of file lines that
/// precede `text` (non-zero only for STATUS.md's body).
fn push_conflict_violation(
    out: &mut Vec<Violation>,
    path: &Path,
    text: &str,
    line_offset: usize,
) {
    let trios = conflict_trios(text);
    let Some(&(open, mid, close)) = trios.first() else {
        return;
    };
    let file_line = |n: usize| -> u32 {
        // CAST: a line number past u32::MAX cannot occur in a file that
        // fits in memory on any supported target; saturate defensively.
        u32::try_from(n + line_offset).unwrap_or(u32::MAX)
    };
    let regions = if trios.len() > 1 {
        format!("{} conflict regions; first: ", trios.len())
    } else {
        String::new()
    };
    out.push(Violation {
        file: path.to_path_buf(),
        line: Some(file_line(open)),
        code: ViolationCode::ConflictMarkers,
        message: format!(
            "{regions}`<<<<<<<` at line {o}, `=======` at line {m}, `>>>>>>>` at line {c}",
            o = file_line(open),
            m = file_line(mid),
            c = file_line(close),
        ),
    });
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

/// `true` iff `prompt` (already trimmed) is wrapped in an outer
/// `~~…~~` strike. Mirrors the `len >= 4` guard the parser's own
/// `strip_outer_strike` uses, so a bare `~~` is never treated as an
/// empty struck wrap.
fn is_struck(prompt: &str) -> bool {
    prompt.len() >= 4 && prompt.starts_with("~~") && prompt.ends_with("~~")
}

/// Re-scan `raw` for `## Q-NNN <prompt>` header lines and return each
/// question's canonical ID paired with whether its RAW (pre-strip)
/// header prompt was struck.
///
/// This exists only because the strict parser ([`questions::parse_questions`])
/// strips the strike whenever a tombstone is present, so a
/// tombstone-with-no-strike drift is invisible on the parsed
/// [`questions::Question`] — this function re-reads the header text
/// directly to recover it. Lines that do not match the header shape are
/// skipped (malformed input is [`check_questions_format`]'s job, not
/// this one's).
fn raw_question_headers(raw: &str) -> Vec<(String, bool)> {
    // Mirrors the H2 token shape in `questions::parse_questions` (`##`
    // then `Q-<digits>` then the rest of the line as prompt).
    let header = regex::Regex::new(r"^##\s+Q-(\d+)\s*(.*)$").expect("header regex compiles");
    let mut out = Vec::new();
    for line in raw.lines() {
        let Some(caps) = header.captures(line) else {
            continue;
        };
        let Some(rank_str) = caps.get(1) else { continue };
        let Ok(rank) = rank_str.as_str().parse::<u32>() else {
            continue;
        };
        let prompt_raw = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        out.push((questions::format_q_id(rank), is_struck(prompt_raw)));
    }
    out
}

/// Detect drift between a question's `~~…~~` header strike and its
/// `*dismissed:*` tombstone for `topic` (ripple-integrity leaf, D6/D13).
///
/// Two drift shapes, both surfaced as [`ViolationCode::QuestionStrikeDrift`]:
/// - a struck header (`## Q-NNN ~~prompt~~`) with NO tombstone
///   underneath — detectable straight off the parsed model: the parser
///   only strips the strike when `dismissed.is_some()`
///   (`questions::parse_questions_str`), so an un-stripped `~~…~~`
///   prompt on a non-dismissed question IS this drift, by construction;
/// - a tombstone with NO struck header — invisible on the parsed model
///   (the strike is stripped away on read whenever it matches a
///   tombstone), so [`raw_question_headers`] re-scans the file text.
///
/// Detection-only: no umbod command rewrites QUESTIONS.md semantic
/// content on its own.
///
/// A `QUESTIONS.md` that fails strict parsing is not re-diagnosed here
/// — [`check_questions_format`] already reports that failure, and both
/// re-reads below fail closed (`Ok(())`, no violations) rather than
/// double-reporting a parse error under a second code.
///
/// # Errors
///
/// Returns `Err(Vec<Violation>)` with one entry per drifted question.
pub fn check_question_strike_drift(topic: &Topic) -> Result<(), Vec<Violation>> {
    let Ok(qs) = questions::parse_questions(&topic.questions_path) else {
        return Ok(());
    };
    let Ok(raw) = fs::read_to_string(&topic.questions_path) else {
        return Ok(());
    };

    let mut violations = Vec::new();

    // Direction 1: struck prompt, no tombstone.
    for q in &qs {
        if q.dismissed.is_none() && is_struck(&q.prompt) {
            violations.push(Violation::whole_file(
                topic.questions_path.clone(),
                ViolationCode::QuestionStrikeDrift,
                format!(
                    "{}: prompt is struck (`~~…~~`) but has no `*dismissed:*` tombstone",
                    q.id
                ),
            ));
        }
    }

    // Direction 2: tombstone, no struck header.
    let dismissed_ids: std::collections::HashSet<&str> = qs
        .iter()
        .filter(|q| q.dismissed.is_some())
        .map(|q| q.id.as_str())
        .collect();
    for (id, struck) in raw_question_headers(&raw) {
        if dismissed_ids.contains(id.as_str()) && !struck {
            violations.push(Violation::whole_file(
                topic.questions_path.clone(),
                ViolationCode::QuestionStrikeDrift,
                format!(
                    "{id}: has a `*dismissed:*` tombstone but its header is not struck (`~~…~~`)"
                ),
            ));
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Outcome of [`scan_cycle_immutability`]: the violations and the
/// advisories one pass over a topic's tagged cycles produced.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImmutabilityScan {
    /// Cycles whose on-disk digest differs from the stored one, or whose
    /// check could not run.
    pub violations: Vec<Violation>,
    /// Facts that are not violations (see [`ValidationReport::advisories`]).
    pub advisories: Vec<String>,
}

/// Map a failed per-cycle immutability probe to its violation.
fn immutability_violation(topic: &Topic, n: u32, err: CyclesError) -> Violation {
    match err {
        CyclesError::ImmutabilityDrift { path, message } => Violation::whole_file(
            PathBuf::from(path),
            ViolationCode::CycleDirHashDrift,
            message,
        ),
        other => Violation::whole_file(
            cycles::cycle_dir_path(topic, n),
            ViolationCode::CycleDirHashDrift,
            format!("immutability check failed: {other}"),
        ),
    }
}

/// Verify cycle-dir immutability for every finalized cycle of `topic`,
/// returning violations and advisories separately.
///
/// Iterates `cycle/<slug>/*` tags via [`crate::git_ops::list_cycle_tags`].
/// For each tagged cycle:
/// - the stored hash ref `refs/umbod/cycle-hashes/<slug>/<NNN>` is
///   absent: an advisory, never a violation. A normal clone fetches tags
///   but not `refs/umbod/*`, and the installed pre-commit hook is
///   `exec umbod validate`, so a violation here would block every commit
///   in every such clone. Nothing is compared for that cycle;
/// - the ref is present and the recomputed digest differs (or the ref is
///   malformed, or the cycle files cannot be read): a
///   [`ViolationCode::CycleDirHashDrift`] violation.
///
/// On-disk cycles that are *not* tagged are intentionally skipped here:
/// an in-progress `cycle-NNN/` is structurally untagged until
/// `finish-cycle` stamps it.
///
/// A failure to list cycle tags itself surfaces as a single violation
/// pointing at `topic.cycles_dir` so the report stays actionable.
#[must_use]
pub fn scan_cycle_immutability(topic: &Topic, repo: &Repository) -> ImmutabilityScan {
    let mut scan = ImmutabilityScan::default();
    let tags = match crate::git_ops::list_cycle_tags(repo, &topic.slug) {
        Ok(t) => t,
        Err(err) => {
            scan.violations.push(Violation::whole_file(
                topic.cycles_dir.clone(),
                ViolationCode::CycleDirHashDrift,
                format!("could not enumerate cycle tags: {err}"),
            ));
            return scan;
        }
    };
    for (n, _oid) in tags {
        match cycles::load_cycle_hash(repo, &topic.slug, n) {
            Ok(None) => {
                scan.advisories.push(format!(
                    "cycle/{slug}/{n:03} is tagged but `{ref_name}` does not exist in this \
                     repository; immutability is not checked for it",
                    slug = topic.slug,
                    ref_name = cycles::cycle_hash_ref_name(&topic.slug, n),
                ));
                continue;
            }
            Ok(Some(_)) => {}
            Err(err) => {
                scan.violations.push(immutability_violation(topic, n, err));
                continue;
            }
        }
        if let Err(err) = cycles::check_cycle_immutability(topic, repo, n) {
            scan.violations.push(immutability_violation(topic, n, err));
        }
    }
    scan
}

/// Verify cycle-dir immutability for every finalized cycle of `topic`.
///
/// The violations half of [`scan_cycle_immutability`]; the advisories
/// (a tagged cycle with no stored hash ref) reach the report through
/// [`validate_topic`].
///
/// # Errors
///
/// Aggregates one violation per drifted cycle (see
/// [`scan_cycle_immutability`]).
pub fn check_cycle_immutability(
    topic: &Topic,
    repo: &Repository,
) -> Result<(), Vec<Violation>> {
    let scan = scan_cycle_immutability(topic, repo);
    if scan.violations.is_empty() {
        Ok(())
    } else {
        Err(scan.violations)
    }
}

/// Collect workdir-relative paths whose index blob differs from HEAD
/// — i.e. the set of paths a `git commit` would actually record.
///
/// Returns an empty vec when HEAD is unborn (no commits yet) or when
/// either side cannot be diff-walked; this conservative degradation
/// matches the rest of the hook surface (we never block on a probe
/// failure, we just skip the check for the affected topic).
///
/// The output uses forward-slash paths — git's wire format — so
/// callers can prefix-match against canonical
/// `__threads__/<slug>/...` strings without per-platform separator
/// handling.
fn staged_paths_changed_from_head(repo: &Repository) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let head_tree = match repo.head().and_then(|h| h.peel_to_tree()) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let diff = match repo.diff_tree_to_index(Some(&head_tree), None, None) {
        Ok(d) => d,
        Err(_) => return out,
    };
    diff.foreach(
        &mut |delta, _progress| {
            // For added / modified / typechange / renamed / copied
            // entries we want the new_file side; for deleted we'd want
            // old_file. INTENT/tagged-cycle protection cares about
            // *writes* so we focus on new_file.path.
            if let Some(p) = delta.new_file().path().and_then(|p| p.to_str()) {
                out.push(p.to_owned());
            }
            true
        },
        None,
        None,
        None,
    )
    .ok();
    out
}

/// Reject any staged path under a *tagged* cycle directory at commit time.
///
/// Iterates `cycle/<slug>/<NNN>` tags via
/// [`crate::git_ops::list_cycle_tags`] for `topic`, derives the path
/// prefix `__threads__/<slug>/cycles/cycle-NNN/`, and walks the git
/// index *delta against HEAD* (paths that this commit would actually
/// record) looking for entries beginning with any such prefix. Each
/// match surfaces as a [`ViolationCode::TaggedCycleStaged`] violation
/// naming the offending workdir path and the tag that seals its cycle.
///
/// The check is additive with respect to
/// [`check_cycle_immutability`] — that one runs the post-hoc digest
/// comparison and catches tampering between commits, but it cannot
/// fire on a *staged but uncommitted* mutation (the cycle's stored
/// hash still matches the on-disk file because the staged hunk lives
/// only in the index). This function closes that gap by rejecting at
/// the staging boundary, before the bad commit ever touches HEAD.
///
/// Cycle directories that are *not* tagged (mid-cycle working state)
/// are intentionally **not** rejected here — staging into them is the
/// legitimate per-commit shape between `begin-cycle` and
/// `finish-cycle`. Paths already present in HEAD (the cycle dir was
/// committed at finalize time) are skipped because they appear in the
/// index but not in the delta.
///
/// # Errors
///
/// Returns a single violation pointing at `topic.cycles_dir` when the
/// tag namespace cannot be enumerated (libgit2 failure). Otherwise
/// returns one violation per matched index-delta entry.
pub fn check_staged_paths_against_tagged_cycles(
    topic: &Topic,
    repo: &Repository,
) -> Result<(), Vec<Violation>> {
    let tags = match crate::git_ops::list_cycle_tags(repo, &topic.slug) {
        Ok(t) => t,
        Err(err) => {
            return Err(vec![Violation::whole_file(
                topic.cycles_dir.clone(),
                ViolationCode::TaggedCycleStaged,
                format!("could not enumerate cycle tags: {err}"),
            )]);
        }
    };
    if tags.is_empty() {
        // No tagged cycles for this topic; nothing to reject.
        return Ok(());
    }

    // Derive the canonical workdir-relative prefixes. The delta uses
    // forward-slash paths regardless of host OS, so the prefix uses
    // forward slashes literally.
    let prefixes: Vec<(u32, String)> = tags
        .iter()
        .map(|(n, _oid)| {
            (
                *n,
                format!(
                    "__threads__/{slug}/cycles/cycle-{n:03}/",
                    slug = topic.slug,
                ),
            )
        })
        .collect();

    let staged_paths = staged_paths_changed_from_head(repo);
    let workdir = repo.workdir();
    let mut out: Vec<Violation> = Vec::new();
    for path_str in &staged_paths {
        let Some(sealed_n) = prefixes
            .iter()
            .find(|(_, p)| path_str.starts_with(p.as_str()))
            .map(|(n, _)| *n)
        else {
            continue;
        };
        let file_path = workdir
            .map(|w| w.join(path_str))
            .unwrap_or_else(|| PathBuf::from(path_str));
        out.push(Violation::whole_file(
            file_path,
            ViolationCode::TaggedCycleStaged,
            format!(
                "`{path_str}` is staged under cycle-{sealed_n:03}, which is sealed \
                 by tag `cycle/{slug}/{sealed_n:03}`; finalized cycles are \
                 immutable per protocol",
                slug = topic.slug,
            ),
        ));
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// Reject staged modifications to `__threads__/<slug>/INTENT.md` when
/// HEAD is on a `topic/*` branch.
///
/// INTENT.md is PI-write-only per `folder-spec.md` §2 role asymmetry:
/// the brief is authored on `main` (via the PI's normal editor) and
/// acknowledged by the LLM through `umbod ack` (also on `main`). A
/// direct edit from a worker branch silently overwrites the
/// resolution-shaped signal trail (the per-revision content hash is
/// what triggers `IntentRevised`); the pre-commit hook closes that
/// window by rejecting the staged path.
///
/// Behaviour:
/// 1. Resolve HEAD's topic slug via
///    [`crate::git_ops::topic_slug_from_head`]. If HEAD is detached,
///    the repo has no commits yet, or HEAD is on any non-`topic/*`
///    branch, that helper returns `None` and this check returns
///    `Ok(())` immediately — the rule is asymmetric, the PI's own
///    `main`-anchored edits are legitimate.
/// 2. Open the git index. Scan entries equal to
///    `__threads__/<topic.slug>/INTENT.md` (the canonical
///    workdir-relative path for this topic's brief).
/// 3. Emit one [`ViolationCode::IntentWriteOnTopic`] violation per
///    match.
///
/// The match is scoped per-topic rather than globally because
/// [`validate_topic`] runs once per topic and a global scan would
/// produce duplicate violations. A cross-topic edit
/// (staging `__threads__/other-topic/INTENT.md` from
/// `topic/test-topic`) surfaces when the aggregator visits
/// `other-topic`.
///
/// # Errors
///
/// Returns a single violation pointing at `topic.intent_path` when the
/// index cannot be opened (libgit2 failure). HEAD-read failures
/// degrade to `Ok(())` — a repo without HEAD has no commits yet and
/// the rule cannot apply.
pub fn check_intent_write_protection(
    topic: &Topic,
    repo: &Repository,
) -> Result<(), Vec<Violation>> {
    // Step 1: branch gate. Detached HEAD, an unborn repo (no commits
    // yet), or any non-`topic/*` branch all collapse to the same
    // no-op — the PI's `main` commits must not be rejected by this
    // check. See `crate::git_ops::topic_slug_from_head` for the shared
    // implementation.
    let Some(head_slug) = crate::git_ops::topic_slug_from_head(repo) else {
        return Ok(());
    };

    // Step 2: enumerate the staged delta against HEAD — paths this
    // commit would actually record. An INTENT.md entry that has not
    // changed since HEAD (the brief was authored on `main` and
    // inherited onto the topic branch) MUST NOT trip the rule.
    let staged_paths = staged_paths_changed_from_head(repo);

    // Step 3: scope to this topic's INTENT path.
    let expected = format!("__threads__/{slug}/INTENT.md", slug = topic.slug);
    let mut out: Vec<Violation> = Vec::new();
    for path_str in &staged_paths {
        if path_str != expected.as_str() {
            continue;
        }
        out.push(Violation::whole_file(
            topic.intent_path.clone(),
            ViolationCode::IntentWriteOnTopic,
            format!(
                "`{path_str}` is staged on `topic/{head_slug}`; INTENT.md is \
                 PI-write-only"
            ),
        ));
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

/// Verify INTENT.md is present and non-empty.
///
/// INTENT.md is the PI-authored brief; a missing or empty INTENT.md is
/// reported as a fact about the file, never filled in.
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
/// A missing INBOX.md or QUESTIONS.md surfaces as
/// [`ViolationCode::MissingPiFile`]. INTENT.md is excluded here (see
/// [`check_intent_present`]).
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
                format!("{label} is missing"),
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
    /// Number of primitive checks executed (always 10 in the current
    /// hook-side taxonomy: status schema, status topic/folder match,
    /// questions format, question strike drift, intent present, pi-files
    /// present, conflict markers, cycle-immutability, tagged-cycle-staged,
    /// intent-write-on-topic). The orphan-cycle predicate was relocated
    /// to `status` / `begin-cycle`; it does not contribute to the count
    /// here.
    pub checks_run: u32,
    /// Facts about this topic that are not violations and never change
    /// the exit code: today, a tagged cycle with no
    /// `refs/umbod/cycle-hashes/<slug>/<NNN>` ref in this repository
    /// (a clone fetches tags, not `refs/umbod/*`). Each entry states the
    /// fact only.
    pub advisories: Vec<String>,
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
/// 2. [`check_status_topic_matches_folder`]
/// 3. [`check_questions_format`]
/// 4. [`check_question_strike_drift`]
/// 5. [`check_intent_present`]
/// 6. [`check_pi_files_present`]
/// 7. [`check_conflict_markers`]
/// 8. [`check_cycle_immutability`]
/// 9. [`check_staged_paths_against_tagged_cycles`]
/// 10. [`check_intent_write_protection`]
///
/// `project_root` is the path that contains `__threads__/`. The git
/// repository handle `repo` is opened once by [`validate_project`] and
/// reused across topics; the cycle-immutability and staged-paths
/// primitives consult it.
///
/// The orphan-cycle predicate ([`cycles::detect_orphan_cycle`]) is
/// intentionally **not** wired in here. Run on every commit it would
/// reject the structural in-progress state of every open cycle
/// (`cycle-NNN/` exists, tag not yet stamped), forcing `--no-verify`.
/// `begin-cycle` uses it to refuse the resume path, and `status`
/// surfaces a one-line advisory.
///
/// The staged-paths check is *additive* to the post-hoc immutability
/// digest comparison: the digest catches direct-disk tampering between
/// commits, the staged-paths check catches the bad commit at staging
/// time. Both contribute to the hook's violation list.
///
/// A tagged cycle with no stored hash ref is not a violation: the
/// immutability scan reports it in [`ValidationReport::advisories`],
/// which never affects whether the report [`is_clean`](ValidationReport::is_clean).
#[must_use]
pub fn validate_topic(
    topic: &Topic,
    repo: &Repository,
    _project_root: &Path,
) -> ValidationReport {
    let mut violations: Vec<Violation> = Vec::new();
    let mut checks_run: u32 = 0;

    fn absorb(
        result: Result<(), Vec<Violation>>,
        violations: &mut Vec<Violation>,
        count: &mut u32,
    ) {
        *count = count.saturating_add(1);
        if let Err(mut v) = result {
            violations.append(&mut v);
        }
    }

    absorb(check_status_schema(topic), &mut violations, &mut checks_run);
    absorb(
        check_status_topic_matches_folder(topic),
        &mut violations,
        &mut checks_run,
    );
    absorb(check_questions_format(topic), &mut violations, &mut checks_run);
    absorb(
        check_question_strike_drift(topic),
        &mut violations,
        &mut checks_run,
    );
    absorb(check_intent_present(topic), &mut violations, &mut checks_run);
    absorb(check_pi_files_present(topic), &mut violations, &mut checks_run);
    absorb(check_conflict_markers(topic), &mut violations, &mut checks_run);

    // The immutability scan is the one check that also yields advisories.
    let scan = scan_cycle_immutability(topic, repo);
    checks_run = checks_run.saturating_add(1);
    violations.extend(scan.violations);
    let advisories = scan.advisories;

    absorb(
        check_staged_paths_against_tagged_cycles(topic, repo),
        &mut violations,
        &mut checks_run,
    );
    absorb(
        check_intent_write_protection(topic, repo),
        &mut violations,
        &mut checks_run,
    );

    ValidationReport {
        topic: topic.slug.clone(),
        violations,
        checks_run,
        advisories,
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
        // ENTRY-KEY missing: not an enumerate-time condition (edit is
        // the only path that yields it) but the match must stay
        // exhaustiveness-clean, so surface it as an enumeration error.
        Err(TopicsError::EntryKeyNotFound { key }) => {
            Err(ValidateError::Enumerate(TopicsError::EntryKeyNotFound {
                key,
            }))
        }
        // STATUS parse failed for at least one topic → fall back to
        // lenient walk and record per-topic violations.
        Err(
            TopicsError::StatusParse(_)
            | TopicsError::Io { .. }
            | TopicsError::TopicNotFound { .. },
        ) => {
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
                    advisories: Vec::new(),
                });
            }
        }
    }
    Ok(out)
}
