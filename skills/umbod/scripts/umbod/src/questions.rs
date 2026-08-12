//! Standardized `QUESTIONS.md` parser, classifier, and writer.
//!
//! Format (R01 §"Standardized format for QUESTIONS.md"):
//!
//! ```text
//! # Questions
//!
//! ## Q-001 Does the disulfide bond pattern match the canonical knot?
//! *asked: cycle-002*
//! *priority: hard*
//! *answer:*
//!
//! ## Q-002 Concentration range for the binding assay?
//! *asked: cycle-003*
//! *priority: soft*
//! *answer:* 1 nM to 10 µM, log-spaced. — PI, 2026-05-04
//! ```
//!
//! Rules:
//! - Each question is an `## Q-NNN <prompt>` H2 with a non-empty prompt.
//! - The `*asked: cycle-N*` line is optional; absent → `asked_cycle: None`.
//! - The `*priority: soft*` / `*priority: hard*` line is optional. When
//!   present it controls whether the question gates the topic FSM:
//!   `hard` open questions flip the topic to `blocked` at wake; `soft`
//!   open questions are surfaced in the dashboards but do not block the
//!   cycle. **Absence-of-line defaults to `hard`** so any QUESTIONS.md
//!   authored before this field existed keeps the original "ask blocks"
//!   semantic untouched.
//! - The `*answer:*` line is required. Anything between `*answer:*` and the
//!   next `## ` (or EOF) — including content on the same line as
//!   `*answer:*` itself — is the answer body.
//! - A question is **open** iff its answer body is empty/whitespace.
//! - Q-IDs are zero-padded to at least 3 digits: `Q-001`, …, `Q-100`,
//!   `Q-1000`. Ranks 1–999 always print three digits; ≥ 1000 prints
//!   the natural width.
//!
//! Strictness: the [`parse_questions`] parser is strict. Malformed sections
//! (missing `*answer:*` line, duplicate Q-ID, missing prompt, malformed
//! Q-ID) produce [`QuestionsError`]. The `validate` module surfaces these
//! as user-facing warnings. An unrecognised `*priority:* …` value is NOT
//! a strict error — the parser falls back to `hard` so a typo cannot
//! silently demote a blocking question to soft.

use std::fs;
use std::io::Write as _;
use std::path::Path;

use regex::Regex;

use crate::topics::Topic;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Per-question priority that controls whether an open question gates
/// the topic FSM.
///
/// `Hard` is the legacy / default behaviour: an open hard question flips
/// the topic to `blocked` at the next `wake` so the LLM stops producing
/// progress-shaped output until the PI answers. `Soft` records the
/// steering question without halting the cycle — the topic keeps running
/// while the LLM works around the open question.
///
/// Absence of a `*priority:*` line in `QUESTIONS.md` parses as
/// [`QuestionPriority::Hard`] so any file authored before this field
/// existed retains the original blocking semantic.
// EXHAUSTIVE: the soft/hard split is the closed taxonomy R01-amendment
// fixed for the umbod-ask softening change. Adding a third tier would be
// a protocol-visible amendment, not a forward-compat hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuestionPriority {
    /// Open question gates the topic FSM (legacy default).
    #[default]
    Hard,
    /// Open question is recorded for steering but does not block the cycle.
    Soft,
}

impl QuestionPriority {
    /// Lower-case label used in the `*priority: <label>*` metadata line
    /// and in JSON output. Round-trips through [`Self::parse`].
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hard => "hard",
            Self::Soft => "soft",
        }
    }

    /// Parse a label as written between the italic markers
    /// (`hard` / `soft`). Returns `None` for any other value so the
    /// caller can decide how to recover; [`parse_or_default`] folds the
    /// failure into the legacy `Hard` default.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "hard" => Some(Self::Hard),
            "soft" => Some(Self::Soft),
            _ => None,
        }
    }

    /// Lenient parser used by the strict question parser: unrecognised
    /// values fall back to [`Self::Hard`] so a typo cannot silently
    /// demote a blocking question to soft. The `validate` module
    /// surfaces unknown labels as a separate user-facing warning.
    #[must_use]
    pub fn parse_or_default(s: &str) -> Self {
        Self::parse(s).unwrap_or_default()
    }
}

/// Three-way question status with precedence **dismissed > answered >
/// open**. [`Self::label`] is the sole mint point for the status
/// string (`"open"` / `"answered"` / `"dismissed"`) anywhere in the
/// crate — every consumer that needs the label goes through here
/// rather than re-deriving it from `is_open()` / `answer.is_some()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuestionStatus {
    /// No answer, no dismissal.
    Open,
    /// Has an answer body; not dismissed.
    Answered,
    /// A `*dismissed:*` tombstone is present, regardless of whether an
    /// answer also exists underneath it.
    Dismissed,
}

impl QuestionStatus {
    /// Lower-case label used in JSON output and human-facing text.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Answered => "answered",
            Self::Dismissed => "dismissed",
        }
    }
}

/// Who performed a dismissal / withdrawal.
///
/// `Pi` is the PI dismissing a question outright; `Agent` is the LLM
/// withdrawing a question it asked (e.g. it became moot). Kept as its
/// own enum (rather than reusing a generic "author" type elsewhere in
/// the crate) because the tombstone grammar only ever names these two
/// parties and the distinction is security-load-bearing: an agent
/// withdrawal must never be mistaken for a PI signal downstream (see
/// [`dismissed_re`]'s lenient-parse note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DismissActor {
    /// The PI dismissed the question.
    Pi,
    /// The agent withdrew the question it asked.
    Agent,
}

impl DismissActor {
    /// Label used in the `— <actor>, <date>` signature suffix. Round-trips
    /// through the lenient match in [`dismissed_re`]'s caller.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pi => "PI",
            Self::Agent => "agent",
        }
    }
}

/// Parsed `*dismissed:*` tombstone. Persists as
/// `*dismissed: <reason> — <PI|agent>, <date>*`; this struct is the
/// parsed form attached to [`Question::dismissed`].
///
/// The tombstone is authoritative for dismissal status; the `~~…~~`
/// strike on the H2 prompt is purely visual (see [`serialize_section`]
/// and the strike-stripping note on the parser).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dismissal {
    /// Who dismissed the question. `None` when the signature suffix at
    /// the end of the tombstone did not parse as `PI` or `agent` — the
    /// LENIENT fallback never promotes an unparseable suffix to `Pi`
    /// (see [`dismissed_re`]).
    pub actor: Option<DismissActor>,
    /// The reason text (signature suffix stripped, when present).
    pub body: String,
    /// The date from the signature suffix, `None` when it did not parse.
    pub date: Option<String>,
}

/// Parsed view of a single H2 section in a `QUESTIONS.md` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Canonical zero-padded ID (e.g. `Q-001`).
    pub id: String,
    /// Cycle number captured from `*asked: cycle-N*` if present.
    pub asked_cycle: Option<u32>,
    /// Prompt text following the Q-ID on the H2 line. Trimmed. The
    /// outer `~~…~~` strike is stripped when [`Self::dismissed`] is
    /// `Some` (the tombstone is authoritative; see [`Self::status`]).
    pub prompt: String,
    /// Per-question priority. `Hard` is the default both for newly
    /// minted questions written without the `--hard` flag opt-out (see
    /// [`append_question`]) and for legacy files authored before this
    /// field existed (absent `*priority:*` line → `Hard`).
    pub priority: QuestionPriority,
    /// Answer body. `None` iff the answer block is empty/whitespace,
    /// indicating an *open* question. The discriminant is set so a
    /// caller can match `q.answer.is_none()` directly without re-running
    /// the trim test.
    pub answer: Option<String>,
    /// Dismissal tombstone, `None` when the question was never
    /// dismissed (this is also what any `QUESTIONS.md` authored before
    /// this field existed parses as, byte-for-byte).
    pub dismissed: Option<Dismissal>,
}

impl Question {
    /// Resolve the 3-way status with precedence **dismissed > answered
    /// > open**.
    #[must_use]
    pub fn status(&self) -> QuestionStatus {
        if self.dismissed.is_some() {
            QuestionStatus::Dismissed
        } else if self.answer.is_some() {
            QuestionStatus::Answered
        } else {
            QuestionStatus::Open
        }
    }

    /// `true` iff [`Self::status`] is [`QuestionStatus::Open`]. A
    /// dismissed-but-unanswered question is NOT open — it drops out of
    /// `count_open*`, selection, and the blocked overlay for free.
    #[must_use]
    pub fn is_open(&self) -> bool {
        matches!(self.status(), QuestionStatus::Open)
    }

    /// `true` iff the question is open AND its priority is
    /// [`QuestionPriority::Hard`]. This is the predicate the wake-time
    /// auto-flip rules use to decide whether a topic should be observed
    /// as `blocked`: only hard open questions gate the FSM.
    #[must_use]
    pub fn is_open_hard(&self) -> bool {
        self.is_open() && matches!(self.priority, QuestionPriority::Hard)
    }
}

/// Write mode for answering a question via [`apply_mutation`]'s
/// `Mutation::Answer`: controls how an existing answer is handled.
///
/// `FillOpen` is used when the question has no answer yet (the answer
/// block is empty/whitespace). `Overwrite` and `Append` apply when the
/// question already has an answer; `FillOpen` is refused on answered
/// questions (returns [`QuestionsError::AlreadyAnswered`]).
// EXHAUSTIVE: the three-way refuse/replace/extend policy is closed by
// the design plan's §"Re-answer policy". Adding a fourth mode would be
// a deliberate UX change visible in the CLI contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerMode {
    /// Question is open; fill the empty block. Refused on answered Qs.
    FillOpen,
    /// Replace the existing answer body entirely.
    Overwrite,
    /// Add the new text below the existing body on a new line.
    Append,
}

/// Failure modes for question parsing and writing.
// EXHAUSTIVE: these are every external failure path in the parser; new
// kinds of malformation must extend this enum (and `validate` surfaces
// them in PI-readable form).
#[derive(Debug, thiserror::Error)]
pub enum QuestionsError {
    /// I/O failure reading or writing `QUESTIONS.md`.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// `## Q-NNN` header had no prompt text after the Q-ID.
    #[error("malformed question {id} in {path}: missing prompt after Q-ID")]
    MissingPrompt {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The Q-ID whose prompt was missing.
        id: String,
    },
    /// Section was opened with `## Q-NNN …` but no `*answer:*` line was
    /// found before the next `## ` or EOF.
    #[error("malformed question {id} in {path}: missing `*answer:*` line")]
    MissingAnswer {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The Q-ID whose answer block was absent.
        id: String,
    },
    /// Two `## Q-NNN` sections shared the same canonical ID.
    #[error("duplicate question id {id} in {path}")]
    DuplicateId {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The Q-ID that appeared more than once.
        id: String,
    },
    /// `## Q-NNN` was not a base-10 number ≥ 1.
    #[error("malformed Q-ID {raw} in {path}: must match Q-\\d+")]
    MalformedId {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The raw H2 fragment that failed validation.
        raw: String,
    },
    /// [`set_answer`] was called with [`AnswerMode::FillOpen`] on a
    /// question that already has an answer. The caller must pass
    /// [`AnswerMode::Overwrite`] or [`AnswerMode::Append`] explicitly.
    #[error("{id} already has an answer in {path}; pass --overwrite to replace or --append to add to it")]
    AlreadyAnswered {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The Q-ID that is already answered.
        id: String,
    },
    /// [`set_answer`] was called with a Q-ID that does not appear in the
    /// file.
    #[error("question {id} not found in {path}")]
    QuestionNotFound {
        /// Path to the `QUESTIONS.md` file.
        path: String,
        /// The Q-ID that was requested but absent.
        id: String,
    },
}

/// Result alias for fallible parsing/writing.
pub type QuestionsResult<T> = std::result::Result<T, QuestionsError>;

fn io_err(path: &Path, source: std::io::Error) -> QuestionsError {
    QuestionsError::Io {
        path: path.display().to_string(),
        source,
    }
}

// ---------------------------------------------------------------------------
// ID formatting
// ---------------------------------------------------------------------------

/// Format a numeric rank as a canonical Q-ID string (`Q-001`, …, `Q-1000`).
///
/// Pads with leading zeros to width 3; numbers ≥ 1000 print at their
/// natural width.
#[must_use]
pub fn format_q_id(rank: u32) -> String {
    format!("Q-{rank:03}")
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// Match `## Q-NNN <prompt>` (the prompt may be empty, which we surface
/// as a strict error). Captures `(rank_str, prompt)`.
fn header_re() -> Regex {
    // The H2 token requires `Q-` then ≥ 1 digit. Strict-mode validation
    // (ensuring the rank is non-zero, padded enough) lives at the
    // call-site.
    Regex::new(r"^##\s+Q-(\d+)\s*(.*)$").expect("question header regex compiles")
}

fn asked_re() -> Regex {
    // `*asked: cycle-N*` — italic markers required; `N` is base-10.
    Regex::new(r"^\*asked:\s*cycle-(\d+)\*\s*$").expect("asked-cycle regex compiles")
}

fn priority_re() -> Regex {
    // `*priority: <label>*` — italic markers required; `<label>` is
    // free-text whose canonical values are `hard` and `soft`. The
    // parser routes the captured label through
    // [`QuestionPriority::parse_or_default`] so an unknown value
    // silently falls back to the safe `Hard` default.
    Regex::new(r"^\*priority:\s*([^*]+?)\s*\*\s*$").expect("priority regex compiles")
}

fn dismissed_re() -> Regex {
    // `*dismissed: <reason> — <PI|agent>, <date>*` — italic markers
    // required. This regex only isolates the `*dismissed: … *` envelope
    // (recognised in the same pre-`*answer:*` metadata slot as
    // `*asked:*` / `*priority:*`); the reason/actor/date breakdown is
    // done by [`parse_signature_suffix`] applied to the captured group,
    // so there is exactly one `— <actor>, <date>` grammar shared with
    // [`signed_body`].
    Regex::new(r"^\*dismissed:\s*(.*?)\s*\*\s*$").expect("dismissed regex compiles")
}

/// Parse a trailing `— <actor>, <date>` signature suffix off `s`.
///
/// The em-dash (`—`, U+2014) is the anchor: everything up to the LAST
/// occurrence is the body, everything after is `<actor>, <date>`
/// (comma-separated, both trimmed). Returns `None` when `s` has no
/// em-dash, or the tail after the last em-dash has no comma, or either
/// side of the comma is empty — any of which means the suffix does not
/// parse and the caller must not guess an actor.
///
/// This is the parsing half of the grammar [`signed_body`] composes, so
/// the answer writer and the dismissal-tombstone reader share exactly
/// one `— <actor>, <date>` shape instead of two parallel ones.
fn parse_signature_suffix(s: &str) -> Option<(&str, &str, &str)> {
    let idx = s.rfind('\u{2014}')?;
    let body = s[..idx].trim_end();
    let tail = s[idx + '\u{2014}'.len_utf8()..].trim();
    let comma = tail.find(',')?;
    let actor = tail[..comma].trim();
    let date = tail[comma + 1..].trim();
    if actor.is_empty() || date.is_empty() {
        return None;
    }
    Some((body, actor, date))
}

/// Parse a `*dismissed:*` line's captured body into a [`Dismissal`].
///
/// LENIENT fallback: when the trailing signature does not parse via
/// [`parse_signature_suffix`] (missing em-dash, missing comma, or an
/// unrecognised actor label), `actor` is `None` and `date` is `None` —
/// NEVER [`DismissActor::Pi`]. An agent withdrawal whose signature got
/// mangled must never be silently read back as a PI signal.
fn parse_dismissal(raw: &str) -> Dismissal {
    match parse_signature_suffix(raw) {
        Some((body, actor_label, date)) => {
            let actor = match actor_label {
                "PI" => Some(DismissActor::Pi),
                "agent" => Some(DismissActor::Agent),
                _ => None,
            };
            Dismissal {
                actor,
                body: body.to_owned(),
                date: Some(date.to_owned()),
            }
        }
        None => Dismissal {
            actor: None,
            body: raw.trim().to_owned(),
            date: None,
        },
    }
}

/// Strip an outermost exact `~~…~~` wrap from `prompt`, returning the
/// inner text. Guards `len >= 4` so a bare `~~` (or shorter) is never
/// treated as an empty struck wrap. Callers only invoke this when a
/// dismissal tombstone is present — the tombstone is authoritative, the
/// strike is purely visual (see [`Question::prompt`]).
fn strip_outer_strike(prompt: &str) -> Option<String> {
    if prompt.len() >= 4 && prompt.starts_with("~~") && prompt.ends_with("~~") {
        Some(prompt[2..prompt.len() - 2].to_owned())
    } else {
        None
    }
}

/// Parse a `QUESTIONS.md`-shaped file at `path` into ordered questions.
///
/// # Errors
///
/// - [`QuestionsError::Io`] — read failure (other than `NotFound`,
///   which yields an empty list).
/// - [`QuestionsError::MalformedId`] — a section header could not be
///   matched as `Q-\d+`.
/// - [`QuestionsError::MissingPrompt`] — Q-ID present but the rest of
///   the H2 line is empty/whitespace.
/// - [`QuestionsError::MissingAnswer`] — section did not contain an
///   `*answer:*` line before the next section or EOF.
/// - [`QuestionsError::DuplicateId`] — same canonical Q-ID appeared
///   twice.
pub fn parse_questions(path: &Path) -> QuestionsResult<Vec<Question>> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(path, e)),
    };
    parse_questions_str(path, &raw)
}

/// Parse a `QUESTIONS.md`-shaped string in memory.
///
/// `path_label` is only used to build error diagnostics; it is not
/// touched on disk. Callers with a real path on hand should prefer
/// [`parse_questions`]; this entry point is for snapshot bytes loaded
/// from git or other in-memory sources.
///
/// # Errors
///
/// Same as [`parse_questions`] minus [`QuestionsError::Io`] (the
/// in-memory parser performs no I/O).
pub fn parse_questions_from_str(
    path_label: &Path,
    raw: &str,
) -> QuestionsResult<Vec<Question>> {
    parse_questions_str(path_label, raw)
}

fn parse_questions_str(path: &Path, raw: &str) -> QuestionsResult<Vec<Question>> {
    let header = header_re();
    let asked = asked_re();
    let priority = priority_re();
    let dismissed = dismissed_re();

    #[derive(Default)]
    struct Pending {
        id: Option<String>,
        rank: u32,
        prompt: String,
        asked_cycle: Option<u32>,
        priority: Option<QuestionPriority>,
        dismissed: Option<Dismissal>,
        answer_seen: bool,
        answer_buf: String,
    }

    let mut out: Vec<Question> = Vec::new();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut pending = Pending::default();
    let mut in_section = false;

    let flush =
        |pending: &mut Pending,
         out: &mut Vec<Question>,
         seen: &mut std::collections::HashSet<String>|
         -> QuestionsResult<()> {
            // INDEX: caller guarantees `pending.id` is `Some` whenever
            // `in_section` is true. We unwrap via take so the buffer is
            // always reset, even on the error path.
            let Some(id) = pending.id.take() else {
                return Ok(());
            };
            let prompt = std::mem::take(&mut pending.prompt);
            let asked_cycle = pending.asked_cycle.take();
            // EXPLICIT: absence of `*priority:*` line resolves to
            // `QuestionPriority::Hard` via the `Default` impl. This
            // preserves blocking semantics for any QUESTIONS.md authored
            // before the field existed.
            let priority = pending.priority.take().unwrap_or_default();
            let dismissed = pending.dismissed.take();
            let answer_raw = std::mem::take(&mut pending.answer_buf);
            let answer_seen = pending.answer_seen;
            pending.answer_seen = false;
            pending.rank = 0;

            if prompt.trim().is_empty() {
                return Err(QuestionsError::MissingPrompt {
                    path: path.display().to_string(),
                    id,
                });
            }
            if !answer_seen {
                return Err(QuestionsError::MissingAnswer {
                    path: path.display().to_string(),
                    id,
                });
            }
            if !seen.insert(id.clone()) {
                return Err(QuestionsError::DuplicateId {
                    path: path.display().to_string(),
                    id,
                });
            }
            let answer = if answer_raw.trim().is_empty() {
                None
            } else {
                // BORROW: trim_end on a String slice — keep leading
                // whitespace intact so multi-line answers preserve
                // intentional indentation.
                Some(answer_raw.trim_end().to_owned())
            };
            // EXPLICIT: the outer `~~…~~` strike is stripped ONLY when a
            // dismissal tombstone is present (the tombstone is
            // authoritative). A prompt that happens to be wrapped in
            // `~~…~~` with NO tombstone is left exactly as written —
            // the tildes stay in the prompt text as a visible mismatch
            // rather than being silently eaten.
            let trimmed_prompt = prompt.trim();
            let final_prompt = if dismissed.is_some() {
                strip_outer_strike(trimmed_prompt).unwrap_or_else(|| trimmed_prompt.to_owned())
            } else {
                trimmed_prompt.to_owned()
            };
            out.push(Question {
                id,
                asked_cycle,
                prompt: final_prompt,
                priority,
                answer,
                dismissed,
            });
            Ok(())
        };

    for line in raw.lines() {
        if let Some(caps) = header.captures(line) {
            // Close out the prior section before starting a new one.
            if in_section {
                flush(&mut pending, &mut out, &mut seen_ids)?;
            }
            in_section = true;
            // CAST: u32::from_str on ≤ 10 digits cannot exceed u32::MAX
            // unless the input has > 10 digits; treat the parse failure
            // as MalformedId.
            let rank_raw = caps.get(1).expect("rank capture").as_str();
            let prompt_raw = caps.get(2).expect("prompt capture").as_str();
            let Ok(rank) = rank_raw.parse::<u32>() else {
                return Err(QuestionsError::MalformedId {
                    path: path.display().to_string(),
                    raw: format!("Q-{rank_raw}"),
                });
            };
            pending.id = Some(format_q_id(rank));
            pending.rank = rank;
            pending.prompt = prompt_raw.to_owned();
            pending.asked_cycle = None;
            pending.priority = None;
            pending.dismissed = None;
            pending.answer_seen = false;
            pending.answer_buf.clear();
        } else if in_section {
            if let Some(caps) = asked.captures(line) {
                if let Some(n) = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok()) {
                    pending.asked_cycle = Some(n);
                }
            } else if let Some(caps) = priority.captures(line) {
                // BORROW: `caps.get(1)` borrows from `line`; we copy via
                // `parse_or_default` into a value-typed enum so the
                // borrow ends with this branch.
                let label = caps.get(1).expect("priority label capture").as_str();
                pending.priority = Some(QuestionPriority::parse_or_default(label));
            } else if let Some(caps) = dismissed.captures(line) {
                let body_raw = caps.get(1).expect("dismissed body capture").as_str();
                pending.dismissed = Some(parse_dismissal(body_raw));
            } else if let Some(tail) = line.strip_prefix("*answer:*") {
                pending.answer_seen = true;
                pending.answer_buf.clear();
                let trimmed = tail.trim_start();
                if !trimmed.is_empty() {
                    pending.answer_buf.push_str(trimmed);
                }
            } else if pending.answer_seen {
                if !pending.answer_buf.is_empty() {
                    pending.answer_buf.push('\n');
                }
                pending.answer_buf.push_str(line);
            }
            // EXPLICIT: lines before `*answer:*` and after the optional
            // `*asked:*` / `*priority:*` lines are intentionally
            // discarded — the format does not assign them a slot.
            // `validate` warns on them via a separate lint.
        }
    }

    if in_section {
        flush(&mut pending, &mut out, &mut seen_ids)?;
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Counting / next-ID
// ---------------------------------------------------------------------------

/// Count open questions for `topic` (i.e. `q.answer.is_none()`),
/// regardless of priority.
///
/// Returns `0` if `QUESTIONS.md` is absent.
///
/// Callers driving the topic FSM should prefer [`count_open_hard`] /
/// [`count_open_hard_at`] so soft open questions do not gate state
/// transitions; this function is kept for non-FSM consumers (e.g.
/// `umbod show` "open questions: N" labels) that intentionally surface
/// the full count.
///
/// # Errors
///
/// Any [`QuestionsError`] from the strict parser. Missing file is
/// silently treated as zero.
pub fn count_open(topic: &Topic) -> QuestionsResult<usize> {
    count_open_at(&topic.questions_path)
}

/// Path-targeted counterpart of [`count_open`] for callers that don't
/// have a [`Topic`] (e.g. the in-place `state::count_open_questions`
/// shim).
///
/// # Errors
///
/// See [`count_open`].
pub fn count_open_at(path: &Path) -> QuestionsResult<usize> {
    let qs = parse_questions(path)?;
    Ok(qs.iter().filter(|q| q.is_open()).count())
}

/// Count *hard* open questions for `topic` — the predicate the wake-time
/// auto-flip rules use to decide whether a topic should be observed as
/// `blocked`.
///
/// Soft open questions are surfaced in `umbod questions`
/// but do not contribute to this count: they record a
/// steering question without halting the cycle. Legacy questions
/// authored before the priority field existed parse as `Hard` per
/// [`QuestionPriority::default`] and therefore still gate the FSM.
///
/// Returns `0` if `QUESTIONS.md` is absent.
///
/// # Errors
///
/// Any [`QuestionsError`] from the strict parser. Missing file is
/// silently treated as zero.
pub fn count_open_hard(topic: &Topic) -> QuestionsResult<usize> {
    count_open_hard_at(&topic.questions_path)
}

/// Path-targeted counterpart of [`count_open_hard`].
///
/// # Errors
///
/// See [`count_open_hard`].
pub fn count_open_hard_at(path: &Path) -> QuestionsResult<usize> {
    let qs = parse_questions(path)?;
    Ok(qs.iter().filter(|q| q.is_open_hard()).count())
}

/// Determine the next Q-ID to mint at `path`.
///
/// Selects `max(rank) + 1` across the parsed questions, padded via
/// [`format_q_id`]. Returns `Q-001` when the file is absent or empty.
///
/// # Errors
///
/// Any [`QuestionsError`] from the strict parser.
pub fn next_q_id(path: &Path) -> QuestionsResult<String> {
    let qs = parse_questions(path)?;
    let max_rank = qs
        .iter()
        .filter_map(|q| {
            // Strip `Q-` and parse. Ranks are by construction valid
            // because `parse_questions` produced them via `format_q_id`.
            q.id.strip_prefix("Q-").and_then(|s| s.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0);
    Ok(format_q_id(max_rank + 1))
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// Atomically append a new question section to `QUESTIONS.md` at `path`.
///
/// Writes:
///
/// ```text
/// ## <new-id> <prompt>
/// *asked: cycle-<N>*       (only when `asked_cycle.is_some()`)
/// *priority: <hard|soft>*
/// *answer:*
///
/// ```
///
/// Behaviour:
/// 1. Creates `path` (with a leading `# Questions\n\n` heading) if absent.
/// 2. Determines the new ID via [`next_q_id`].
/// 3. Ensures the file ends with a blank line before appending so the
///    new H2 begins on its own paragraph.
/// 4. Returns the newly minted Q-ID.
///
/// The `priority` argument is recorded verbatim in a `*priority:* …`
/// line emitted between `*asked:* …` (when present) and `*answer:*`.
/// Hard is the legacy / blocking default; soft records the steering
/// question without flipping the topic to `blocked` at the next wake.
///
/// # Errors
///
/// - [`QuestionsError::Io`] for any I/O failure.
/// - Any [`QuestionsError`] from the strict parser when computing
///   `next_q_id` (i.e. caller cannot append to a malformed file
///   without first repairing it).
pub fn append_question(
    path: &Path,
    prompt: &str,
    asked_cycle: Option<u32>,
    priority: QuestionPriority,
) -> QuestionsResult<String> {
    let new_id = next_q_id(path)?;

    // Read existing content (or seed with the canonical heading if
    // absent) so we can normalize the trailing-blank-line invariant
    // before appending.
    let prior = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(io_err(path, e)),
    };

    let mut buf = if prior.is_empty() {
        String::from("# Questions\n\n")
    } else {
        prior
    };
    // Ensure separation: end with `\n\n` so the new H2 is its own block.
    while !buf.ends_with("\n\n") {
        buf.push('\n');
    }
    buf.push_str("## ");
    buf.push_str(&new_id);
    buf.push(' ');
    buf.push_str(prompt.trim_end());
    buf.push('\n');
    if let Some(cycle) = asked_cycle {
        buf.push_str(&format!("*asked: cycle-{cycle}*\n"));
    }
    buf.push_str(&format!("*priority: {label}*\n", label = priority.label()));
    buf.push_str("*answer:*\n\n");

    // Atomic write: temp + rename.
    let parent = path
        .parent()
        .ok_or_else(|| QuestionsError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "QUESTIONS.md path has no parent directory",
            ),
        })?;
    let file_name = path
        .file_name()
        .ok_or_else(|| QuestionsError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "QUESTIONS.md path has no file name",
            ),
        })?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(".tmp");
    let tmp_path = parent.join(tmp_name);
    {
        let mut f = fs::File::create(&tmp_path).map_err(|source| io_err(&tmp_path, source))?;
        f.write_all(buf.as_bytes())
            .map_err(|source| io_err(&tmp_path, source))?;
        f.sync_all().map_err(|source| io_err(&tmp_path, source))?;
    }
    fs::rename(&tmp_path, path).map_err(|source| io_err(path, source))?;
    Ok(new_id)
}

/// Compose `text` with a trailing `— <actor>, <date>` signature.
///
/// The signature is an em-dash (`—`, U+2014), the actor label (e.g.
/// `"PI"` for an answer, or [`DismissActor::label`] for a dismissal
/// tombstone), a comma, and the date. This is the composing half of the
/// grammar [`parse_signature_suffix`] parses back — one shared shape
/// for both the answer writer and the dismissal-tombstone writer, not
/// two parallel ones.
fn signed_body(text: &str, actor: &str, today: &str) -> String {
    format!("{text} \u{2014} {actor}, {today}")
}

// NOTE: the fragile raw-line-surgery writer (`set_answer`) that used to
// live here has been removed. Its replacement is `apply_mutation`
// (single-invariant: locate section → parse → mutate → `serialize_section`
// → replace the whole section), added in a later step of this leaf.
