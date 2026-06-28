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

/// Parsed view of a single H2 section in a `QUESTIONS.md` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Canonical zero-padded ID (e.g. `Q-001`).
    pub id: String,
    /// Cycle number captured from `*asked: cycle-N*` if present.
    pub asked_cycle: Option<u32>,
    /// Prompt text following the Q-ID on the H2 line. Trimmed.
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
}

impl Question {
    /// `true` iff the answer block is empty or whitespace-only.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.answer.is_none()
    }

    /// `true` iff the question is open AND its priority is
    /// [`QuestionPriority::Hard`]. This is the predicate the wake-time
    /// auto-flip rules use to decide whether a topic should be observed
    /// as `blocked`: only hard open questions gate the FSM.
    #[must_use]
    pub const fn is_open_hard(&self) -> bool {
        self.is_open() && matches!(self.priority, QuestionPriority::Hard)
    }
}

/// Write mode for [`set_answer`]: controls how an existing answer is
/// handled.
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

    #[derive(Default)]
    struct Pending {
        id: Option<String>,
        rank: u32,
        prompt: String,
        asked_cycle: Option<u32>,
        priority: Option<QuestionPriority>,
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
            out.push(Question {
                id,
                asked_cycle,
                prompt: prompt.trim().to_owned(),
                priority,
                answer,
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

/// Compose the full answer body with the standard PI signature.
///
/// The signature is an em-dash (`—`, U+2014) followed by ` PI, <today>`.
fn signed_body(text: &str, today: &str) -> String {
    format!("{text} \u{2014} PI, {today}")
}

/// Atomically rewrite the `*answer:*` block for question `q_id` in
/// `QUESTIONS.md` at `path`.
///
/// # Algorithm
///
/// 1. **Parse-first gate**: call [`parse_questions`] to validate the
///    whole file and learn the target question's current state.
///    - [`QuestionsError::QuestionNotFound`] if `q_id` is absent.
///    - [`QuestionsError::AlreadyAnswered`] when the question is already
///      answered and `mode` is [`AnswerMode::FillOpen`].
///    - Any other [`QuestionsError`] for malformed sections (propagated
///      as-is — the file must be repaired before answering).
/// 2. **Raw-line re-scan**: locate `## Q-NNN` header and its `*answer:*`
///    line. A miss here would be an internal invariant break (parse
///    guarantees the block exists), so the scanner `debug_assert!`s
///    rather than returning a user-facing error.
/// 3. **Compose body**: `"<text> — PI, <today>"`.
///    - [`AnswerMode::FillOpen`] / [`AnswerMode::Overwrite`]: replace the
///      existing answer block with `*answer:* <body>`.
///    - [`AnswerMode::Append`]: keep existing body, add a new line with
///      `<body>` below (the parser concatenates follow-on lines so
///      multi-line answers round-trip correctly).
/// 4. **Atomic write**: temp `.QUESTIONS.md.tmp` + [`std::fs::rename`],
///    mirroring [`append_question`].
///
/// # Errors
///
/// - [`QuestionsError::QuestionNotFound`] — `q_id` not in file.
/// - [`QuestionsError::AlreadyAnswered`] — already answered + `FillOpen`.
/// - Any [`QuestionsError`] variant from the strict parser (malformed
///   file, I/O failure, …).
pub fn set_answer(
    path: &Path,
    q_id: &str,
    text: &str,
    mode: AnswerMode,
    today: &str,
) -> QuestionsResult<()> {
    // Step 1: parse-first gate — validates the whole file and establishes
    // whether the target Q exists and is open or answered.
    let questions = parse_questions(path)?;

    // Normalise the requested id via the same zero-pad logic the parser
    // uses so `Q-1` finds the section stored as `Q-001`.
    let canonical_id: String = q_id
        .strip_prefix("Q-")
        .and_then(|s| s.parse::<u32>().ok())
        .map(format_q_id)
        .unwrap_or_else(|| q_id.to_owned());

    let target_q = questions.iter().find(|q| q.id == canonical_id);
    let target_q = match target_q {
        Some(q) => q,
        None => {
            return Err(QuestionsError::QuestionNotFound {
                path: path.display().to_string(),
                id: canonical_id,
            });
        }
    };

    if !target_q.is_open() && mode == AnswerMode::FillOpen {
        return Err(QuestionsError::AlreadyAnswered {
            path: path.display().to_string(),
            id: canonical_id.clone(),
        });
    }

    // Step 2: raw-line re-scan to locate the `## Q-NNN` header and its
    // `*answer:*` line. The parse above guarantees these exist, so a miss
    // is an internal invariant break.
    let raw = fs::read_to_string(path).map_err(|source| io_err(path, source))?;

    // Build a regex that matches the exact canonical header line.
    // BORROW: `canonical_id` is a local `String`; we borrow it into the
    // format here and then own the Regex via `expect`.
    let header_pattern =
        format!(r"^##\s+{}\s", regex::escape(&canonical_id));
    let header_re =
        Regex::new(&header_pattern).expect("set_answer header regex compiles");

    let answer_line_re =
        Regex::new(r"^\*answer:\*").expect("set_answer answer-line regex compiles");

    let new_body = signed_body(text, today);

    let mut lines: Vec<String> = raw.lines().map(str::to_owned).collect();
    // Preserve trailing newline: `str::lines()` drops a final `\n`, so
    // we note whether the original ended with one and restore it.
    let had_trailing_nl = raw.ends_with('\n');

    let mut in_target_section = false;
    let mut answer_line_idx: Option<usize> = None;
    // First non-answer body line after *answer:* and its inline tail:
    // the range of "body continuation lines" to remove on Overwrite.
    let mut body_start_idx: Option<usize> = None;
    let mut body_end_idx: Option<usize> = None; // exclusive

    for (i, line) in lines.iter().enumerate() {
        if header_re.is_match(line) {
            in_target_section = true;
        } else if in_target_section {
            if line.starts_with("## ") {
                // Reached the next section without finding *answer:* —
                // the parse-first gate should have caught this.
                debug_assert!(
                    answer_line_idx.is_some(),
                    "set_answer: parse guaranteed *answer:* exists for {canonical_id} but re-scan missed it"
                );
                break;
            }
            if answer_line_re.is_match(line) {
                answer_line_idx = Some(i);
                // Scan forward for continuation body lines (lines between
                // *answer:* and the next `## ` or EOF that are NOT the
                // *answer:* line itself).
                body_start_idx = Some(i + 1);
                body_end_idx = Some(i + 1); // default: no continuation lines
                for (k, continuation) in lines.iter().enumerate().skip(i + 1) {
                    if continuation.starts_with("## ") {
                        break;
                    }
                    body_end_idx = Some(k + 1);
                }
                break;
            }
        }
    }

    debug_assert!(
        answer_line_idx.is_some(),
        "set_answer: parse guaranteed *answer:* exists for {canonical_id} but raw re-scan failed"
    );

    let ans_idx = answer_line_idx.expect("answer_line_idx set above");
    let body_start = body_start_idx.expect("body_start_idx set above");
    let body_end = body_end_idx.expect("body_end_idx set above");

    // EXHAUSTIVE: the three AnswerMode variants cover all write paths.
    match mode {
        AnswerMode::FillOpen | AnswerMode::Overwrite => {
            // Replace *answer:* line with signed body; remove any
            // continuation lines.
            lines[ans_idx] = format!("*answer:* {new_body}");
            // Remove continuation lines (body_start..body_end), iterating
            // in reverse so indices remain stable after each removal.
            for j in (body_start..body_end).rev() {
                lines.remove(j);
            }
        }
        AnswerMode::Append => {
            // Keep existing *answer:* line and all continuation lines;
            // insert the new signed body right after the last body line.
            // INDEX: body_end is the index just past the last body line
            // (or == body_start when there are no continuation lines).
            // Inserting at body_end places the new line after all existing
            // body content and before the next section or EOF.
            lines.insert(body_end, new_body.clone());
        }
    }

    // Rebuild file text.
    let mut buf = lines.join("\n");
    if had_trailing_nl || buf.is_empty() {
        buf.push('\n');
    }

    // Step 4: atomic write via temp file + rename, mirroring
    // `append_question`.
    let parent = path.parent().ok_or_else(|| QuestionsError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "QUESTIONS.md path has no parent directory",
        ),
    })?;
    let file_name = path.file_name().ok_or_else(|| QuestionsError::Io {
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
    Ok(())
}
