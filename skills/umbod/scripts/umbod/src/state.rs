//! Topic STATUS frontmatter schema, validation, and FSM transitions.
//!
//! Implements the umbod topic state machine derived in R01
//! ("Review synthesis & FSM-first re-derivation" of the design plan).
//! The six [`TopicState`] variants cover the entire lifecycle of a topic;
//! [`Trigger`] enumerates every edge label in the FSM diagram, and
//! [`can_transition`] returns the destination state for a legal
//! `(state, trigger)` pair or a [`TransitionError`] otherwise.
//!
//! This module is intentionally pure: no filesystem, no git, no clock —
//! callers (e.g. `umbod next`, `umbod finish-cycle`) are responsible for
//! observing the world and synthesising the right [`Trigger`].

use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::Path;

/// Lifecycle state of a single topic in the umbod protocol.
///
/// Persisted verbatim in `STATUS.md` frontmatter (see [`StatusFrontmatter`]
/// in later steps) using the kebab-case spellings shown in the design plan.
/// Seven variants only — fewer would lose information per the FSM derivation
/// in R01 (extended with `PiReviewed` so PI acknowledgement is an explicit,
/// persisted state rather than a signal inferred lazily at topic-selection
/// time — see `umbod next`).
// EXHAUSTIVE: the FSM is closed by design — adding an eighth state would be
// a protocol change requiring coordinated edits to STATUS.md schema, the
// transition table, the signal-classification predicates, and `umbod next`
// topic selection. Every match on `TopicState` must therefore be checked
// exhaustively at compile time so a future addition cannot silently slip
// past a stale arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TopicState {
    /// LLM may pick the topic at the next `umbod next` selection.
    Active,
    /// Cycle ended under per-cycle / on-milestones cadence; awaits PI signal.
    NeedsPiReview,
    /// PI ran `umbod ack`; their input is waiting for the LLM to pick up.
    /// Selection-eligible like `Active`, but consumed at `begin-cycle` (→
    /// `Active`) so the LLM knows fresh PI input has been incorporated. Set
    /// only by the explicit `umbod ack` command (`NeedsPiReview →
    /// PiReviewed`).
    PiReviewed,
    /// Legacy state only — nothing produces it anymore (kept for
    /// parse/display of pre-existing `STATUS.md` files). An open hard
    /// question no longer persists a state transition: it is a derived
    /// overlay that `umbod next`/`show`/`questions` compute at read time
    /// from [`crate::questions::count_open_hard`] and render as `blocked`
    /// without ever writing `state: blocked` here.
    Blocked,
    /// PI ran `umbod pause`; LLM skips this topic at `umbod next`
    /// selection until `umbod resume`.
    Paused,
    /// Stall brake fired (N consecutive cycle-done without resolution).
    /// Only `umbod resume` exits — forces explicit PI acknowledgement.
    Stalled,
    /// Topic completed via `umbod close`. `umbod reopen` returns it to active.
    Closed,
}

impl fmt::Display for TopicState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Active => "active",
            Self::NeedsPiReview => "needs-pi-review",
            Self::PiReviewed => "pi-reviewed",
            Self::Blocked => "blocked",
            Self::Paused => "paused",
            Self::Stalled => "stalled",
            Self::Closed => "closed",
        };
        f.write_str(s)
    }
}

/// Edge labels of the topic FSM.
///
/// Each variant corresponds to one transition trigger from R01's FSM
/// diagram. Synthesised by callers from filesystem observations
/// (auto-flip predicates) or explicit CLI invocations.
// EXHAUSTIVE: the trigger set mirrors the FSM diagram one-to-one.
// Adding a new trigger means adding a new edge — a protocol change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// PI ran `umbod ack <topic>` (explicit "I reviewed, continue").
    PiAck,
    /// LLM finished a cycle under per-cycle / on-milestones cadence.
    CycleCompleted,
    /// LLM ran `umbod begin-cycle` on a `pi-reviewed` topic, consuming the
    /// PI input (`PiReviewed → Active`).
    CycleStarted,
    /// PI ran `umbod pause <topic>`.
    UmbodPause,
    /// PI ran `umbod resume <topic>` (exits paused or stalled).
    UmbodResume,
    /// PI ran `umbod close <topic>`.
    UmbodClose,
    /// PI ran `umbod reopen <topic>` (closed → active).
    UmbodReopen,
    /// Stall counter reached `stall_threshold`.
    StallThresholdReached,
    /// LLM raised an escalation in HANDOFF (cycle-done with escalation flag).
    EscalationTriggered,
    /// LLM marked `proposed_resolution: true` in STATUS frontmatter.
    ProposedResolution,
}

/// Reason a `(state, trigger)` pair was rejected.
// EXHAUSTIVE: the rejection taxonomy is fixed — illegal edges and the
// terminal-input case (`closed`) are the only failure modes the FSM
// validator can produce.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransitionError {
    /// No edge from `from` labelled `trigger` exists in the FSM.
    #[error("invalid transition: {trigger:?} not allowed from state {from}")]
    Illegal {
        /// Source state at the time of the trigger.
        from: TopicState,
        /// Trigger that was rejected.
        trigger: Trigger,
    },
}

/// Resolve `(from, trigger)` to the destination state per R01's FSM.
///
/// Pure function — does no I/O. Wire it after observing the world and
/// classifying the observation into a [`Trigger`].
///
/// # Errors
///
/// Returns [`TransitionError::Illegal`] when no FSM edge labelled
/// `trigger` exists from `from`. The variant carries both fields so
/// callers can build a precise diagnostic without re-deriving them.
#[must_use = "the destination state is the only output; ignoring it loses the transition"]
pub const fn can_transition(
    from: TopicState,
    trigger: Trigger,
) -> Result<TopicState, TransitionError> {
    use TopicState::{Active, Blocked, Closed, NeedsPiReview, Paused, PiReviewed, Stalled};
    use Trigger::{
        CycleCompleted, CycleStarted, EscalationTriggered, PiAck, ProposedResolution,
        StallThresholdReached, UmbodClose, UmbodPause, UmbodResume, UmbodReopen,
    };

    let next = match (from, trigger) {
        // From Active
        (Active, CycleCompleted) => NeedsPiReview,
        (Active, EscalationTriggered | ProposedResolution) => NeedsPiReview,
        (Active, UmbodPause) => Paused,
        (Active, UmbodClose) => Closed,
        (Active, StallThresholdReached) => Stalled,

        // From NeedsPiReview — an explicit `umbod ack` moves to the persisted
        // `pi-reviewed` state.
        (NeedsPiReview, PiAck) => PiReviewed,
        (NeedsPiReview, UmbodPause) => Paused,
        (NeedsPiReview, UmbodClose) => Closed,
        (NeedsPiReview, StallThresholdReached) => Stalled,

        // From PiReviewed — consumed at begin-cycle; PI may still pause/close.
        // No stall edge: `umbod ack` resets the stall counter and `pi-reviewed`
        // is a no-op at `umbod next` selection, so the brake is unreachable
        // from here.
        (PiReviewed, CycleStarted) => Active,
        (PiReviewed, UmbodPause) => Paused,
        (PiReviewed, UmbodClose) => Closed,

        // From Blocked — legacy state only (nothing produces it anymore; kept
        // for parse/display of pre-existing STATUS.md files). PI lifecycle
        // controls still apply so a legacy-blocked topic isn't stranded.
        (Blocked, UmbodPause) => Paused,
        (Blocked, UmbodClose) => Closed,

        // From Paused
        (Paused, UmbodResume) => Active,
        (Paused, UmbodClose) => Closed,

        // From Stalled — only UmbodResume exits (no auto-flip).
        (Stalled, UmbodResume) => Active,
        (Stalled, UmbodClose) => Closed,

        // From Closed
        (Closed, UmbodReopen) => Active,

        // Everything else is illegal.
        (from, trigger) => return Err(TransitionError::Illegal { from, trigger }),
    };
    Ok(next)
}

// ===========================================================================
// STATUS.md frontmatter schema (Step 2)
// ===========================================================================

/// PI-set priority surfaced in `umbod status` and `umbod next`.
// EXHAUSTIVE: three levels are sufficient for queue-ordering; adding a
// fourth would change the `umbod next` selection algorithm and is
// intentionally a protocol amendment, not a silent extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    /// Highest queue priority.
    High,
    /// Default priority.
    #[default]
    Normal,
    /// Lowest queue priority.
    Low,
}

/// PI-set review cadence — controls when an LLM cycle flips to
/// `needs-pi-review`.
// EXHAUSTIVE: only two cadences are defined by the protocol. A third
// (e.g. `weekly`) would require new auto-flip predicates and is treated
// as a protocol amendment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewCadence {
    /// Every cycle ends in `needs-pi-review`.
    #[default]
    PerCycle,
    /// Only milestone outcomes flip to `needs-pi-review`.
    OnMilestones,
}

/// Default for the per-topic stall threshold (cycle-done count without a
/// resolution-shaped PI signal before the topic flips to `stalled`).
const DEFAULT_STALL_THRESHOLD: u32 = 3;

const fn default_stall_threshold() -> u32 {
    DEFAULT_STALL_THRESHOLD
}

/// Typed view of the YAML frontmatter at the top of `STATUS.md`.
///
/// Mirrors the schema fixed in R01 §"Frontmatter on `STATUS.md`":
/// `topic`, `state`, `priority`, `review_cadence`, `stall_threshold`,
/// `escalation_reason`, `proposed_resolution`. Cached temporal fields
/// (`last_cycle_at`, `last_pi_signal_at`) are intentionally absent —
/// the design plan rejected them to avoid frontmatter ↔ filesystem
/// drift on iCloud / Dropbox / VirtioFS shares; callers compute them
/// on demand from cycle-dir mtimes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusFrontmatter {
    /// Topic slug. By convention it equals the parent directory name
    /// under `__threads__/`; that equality is not checked today.
    pub topic: String,
    /// Current FSM state.
    pub state: TopicState,
    /// PI-set queue priority.
    #[serde(default)]
    pub priority: Priority,
    /// PI-set cadence for `needs-pi-review` flips.
    #[serde(default)]
    pub review_cadence: ReviewCadence,
    /// Cycle-done count without a resolution-shaped PI signal that flips
    /// the topic to `stalled`. Default `3` per design.
    #[serde(default = "default_stall_threshold")]
    pub stall_threshold: u32,
    /// LLM-set free-form reason when the cycle escalated. `None` when
    /// the cycle did not escalate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation_reason: Option<String>,
    /// LLM marker that the cycle proposes a resolution awaiting PI review.
    #[serde(default)]
    pub proposed_resolution: bool,
}

/// Reasons [`parse_status`] / [`write_status`] can fail.
// EXHAUSTIVE: every external failure mode (I/O, frame parsing, YAML, schema)
// is enumerated. New variants are a protocol-visible addition.
#[derive(Debug, thiserror::Error)]
pub enum StatusError {
    /// I/O failure reading or writing `STATUS.md`.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// File does not contain a YAML frontmatter block delimited by `---`.
    #[error("missing YAML frontmatter in {path}: expected leading `---` fence")]
    MissingFrontmatter {
        /// Path that lacked a frontmatter block.
        path: String,
    },
    /// File starts with `---` but the closing fence was never found.
    #[error("unterminated YAML frontmatter in {path}: closing `---` fence not found")]
    UnterminatedFrontmatter {
        /// Path that had a malformed frontmatter block.
        path: String,
    },
    /// YAML parser rejected the frontmatter contents.
    #[error("invalid YAML frontmatter in {path}: {source}")]
    Yaml {
        /// Path containing the malformed YAML.
        path: String,
        /// Underlying serde_yaml error.
        #[source]
        source: serde_yaml::Error,
    },
    /// Frontmatter parsed but failed schema validation (e.g. empty topic,
    /// threshold out of range). The `topic` field is not compared with
    /// the parent directory name.
    #[error("invalid STATUS schema in {path}: {message}")]
    Schema {
        /// Path with the schema violation.
        path: String,
        /// Human-readable diagnostic.
        message: String,
    },
}

/// Result alias for [`parse_status`] / [`write_status`].
pub type StatusResult<T> = std::result::Result<T, StatusError>;

impl StatusFrontmatter {
    /// Validate fields independently of any filesystem context.
    ///
    /// Checked invariants:
    /// - `topic` is non-empty and contains no whitespace.
    /// - `stall_threshold >= 1` (a threshold of zero would flip on the
    ///   very first cycle-done, defeating the brake).
    ///
    /// # Errors
    ///
    /// Returns [`StatusError::Schema`] with a one-line diagnostic when
    /// any invariant fails. The `path` field is set by the caller via
    /// [`StatusFrontmatter::validate_at`].
    fn validate(&self) -> std::result::Result<(), String> {
        if self.topic.is_empty() {
            return Err("`topic` must not be empty".to_owned());
        }
        if self.topic.chars().any(char::is_whitespace) {
            return Err("`topic` must not contain whitespace".to_owned());
        }
        if self.stall_threshold == 0 {
            return Err("`stall_threshold` must be >= 1".to_owned());
        }
        Ok(())
    }

    /// Validate, attaching `path` to any [`StatusError::Schema`] raised.
    ///
    /// # Errors
    ///
    /// See [`StatusFrontmatter::validate`].
    fn validate_at(&self, path: &Path) -> StatusResult<()> {
        self.validate().map_err(|message| StatusError::Schema {
            path: path.display().to_string(),
            message,
        })
    }
}

/// Read `STATUS.md` and split into typed frontmatter + body string.
///
/// Splits the file on the YAML `---` fences (open at byte 0, close on a
/// line of its own). The body is returned verbatim — including the
/// trailing newline if present — so a round-trip via [`write_status`] is
/// byte-stable for well-formed inputs.
///
/// # Errors
///
/// - [`StatusError::Io`] if the file cannot be read.
/// - [`StatusError::MissingFrontmatter`] if the file does not begin with
///   `---`.
/// - [`StatusError::UnterminatedFrontmatter`] if the closing fence is
///   absent.
/// - [`StatusError::Yaml`] if `serde_yaml` rejects the block.
/// - [`StatusError::Schema`] if parsed fields fail validation
///   (empty topic, zero threshold, etc.).
pub fn parse_status(path: &Path) -> StatusResult<(StatusFrontmatter, String)> {
    let raw = fs::read_to_string(path).map_err(|source| StatusError::Io {
        path: path.display().to_string(),
        source,
    })?;
    parse_status_str(path, &raw)
}

/// Parse a `STATUS.md`-shaped string. Split out from [`parse_status`] so
/// tests can exercise the parser without touching the filesystem.
fn parse_status_str(path: &Path, raw: &str) -> StatusResult<(StatusFrontmatter, String)> {
    // Frame: `---\n<yaml>\n---\n<body>`. Accept `\r\n` as well.
    let after_open = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")).ok_or_else(
        || StatusError::MissingFrontmatter {
            path: path.display().to_string(),
        },
    )?;

    // Find the closing fence on its own line.
    let close_idx = find_closing_fence(after_open).ok_or_else(|| {
        StatusError::UnterminatedFrontmatter {
            path: path.display().to_string(),
        }
    })?;
    // BORROW: yaml_src is a string slice into `raw`; no allocation needed
    // for the parse step — `serde_yaml::from_str` will copy strings it owns.
    let yaml_src = &after_open[..close_idx];
    let after_close = &after_open[close_idx..];

    // Skip the closing fence line itself: `---\n` or `---\r\n` or trailing `---`.
    let body = after_close
        .strip_prefix("---\n")
        .or_else(|| after_close.strip_prefix("---\r\n"))
        .or_else(|| after_close.strip_prefix("---"))
        .unwrap_or(after_close);

    let fm: StatusFrontmatter = serde_yaml::from_str(yaml_src).map_err(|source| StatusError::Yaml {
        path: path.display().to_string(),
        source,
    })?;
    fm.validate_at(path)?;
    Ok((fm, body.to_owned()))
}

/// Locate the next line that consists solely of `---` (LF or CRLF).
/// Returns the byte offset of the start of that line, or `None`.
fn find_closing_fence(s: &str) -> Option<usize> {
    // Walk line by line, tracking byte offsets.
    let mut offset = 0usize;
    for line in s.split_inclusive('\n') {
        // Strip trailing \n (and \r) for the comparison.
        let trimmed = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
        if trimmed == "---" {
            return Some(offset);
        }
        offset += line.len();
    }
    // The final segment may not have a trailing newline.
    let tail = &s[offset..];
    if tail == "---" {
        return Some(offset);
    }
    None
}

/// Atomically write `STATUS.md` from typed frontmatter + body.
///
/// Writes to a sibling temp file then renames into place via
/// [`std::fs::rename`], which is atomic on POSIX when source and
/// destination share a directory. Validates `fm` before opening the
/// temp file so a schema error never leaves a half-written `.tmp`
/// artefact behind.
///
/// # Errors
///
/// - [`StatusError::Schema`] if `fm` fails validation.
/// - [`StatusError::Yaml`] if `serde_yaml` cannot serialize `fm`
///   (essentially impossible for the closed schema, but propagated for
///   completeness).
/// - [`StatusError::Io`] for any I/O failure (create, write, rename).
pub fn write_status(path: &Path, fm: &StatusFrontmatter, body: &str) -> StatusResult<()> {
    fm.validate_at(path)?;
    let yaml = serde_yaml::to_string(fm).map_err(|source| StatusError::Yaml {
        path: path.display().to_string(),
        source,
    })?;

    // Compose the output. `serde_yaml::to_string` already emits a
    // trailing newline; we still defensively normalize so the open
    // fence sits on its own line.
    let yaml_trimmed = yaml.trim_end_matches('\n');
    let mut out = String::with_capacity(yaml_trimmed.len() + body.len() + 16);
    out.push_str("---\n");
    out.push_str(yaml_trimmed);
    out.push_str("\n---\n");
    out.push_str(body);

    // Temp-file + rename for atomicity. Place the temp file in the same
    // directory so `rename` stays within one filesystem.
    let parent = path.parent().ok_or_else(|| StatusError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "STATUS.md path has no parent directory",
        ),
    })?;
    // BORROW: file_name is a borrowed OsStr; we only need it to compose
    // the temp filename, so a single allocation for the temp PathBuf is
    // sufficient.
    let file_name = path.file_name().ok_or_else(|| StatusError::Io {
        path: path.display().to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "STATUS.md path has no file name",
        ),
    })?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(".tmp");
    let tmp_path = parent.join(tmp_name);

    {
        let mut f = fs::File::create(&tmp_path).map_err(|source| StatusError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        f.write_all(out.as_bytes()).map_err(|source| StatusError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
        f.sync_all().map_err(|source| StatusError::Io {
            path: tmp_path.display().to_string(),
            source,
        })?;
    }

    fs::rename(&tmp_path, path).map_err(|source| StatusError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(())
}

// ===========================================================================
// Content-hash predicate (Step 3)
// ===========================================================================

/// Fixed read order for [`pi_files_hash`]. Reordering this list changes
/// every existing snapshot hash and is therefore a protocol-visible
/// change — keep this constant in sync with R01 §"Auto-flip rules".
pub const PI_FILES: [&str; 4] = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"];

/// Content-hash of the four PI-owned files in `topic_root`.
///
/// Reads `INTENT.md`, `INBOX.md`, `QUESTIONS.md`, `STATUS.md` from
/// `topic_root` in the fixed order given by [`PI_FILES`], concatenates
/// each file's bytes with a `<filename>:<bytes>\0` framing, and returns
/// the SHA-256 of the framed concatenation. The framing prevents
/// boundary-injection attacks: appending the contents of one file to
/// another and renaming cannot produce a colliding hash, because the
/// framing prefix differs.
///
/// **Missing files are treated as empty.** A topic that has not yet
/// received an INBOX entry, for instance, hashes deterministically with
/// an empty `INBOX.md` slot — equivalent to the `touch INBOX.md` case.
///
/// **mtime-independent.** The hash is computed strictly from file
/// contents; touching a file without changing its bytes does not
/// change the hash. This is load-bearing for the auto-flip predicate
/// on iCloud / Dropbox / VirtioFS shares where sync events rewrite
/// mtimes without altering content (see R01 §"Auto-flip rules" point 1).
///
/// # Errors
///
/// Returns [`std::io::Error`] only for *non-`NotFound`* failures (e.g.
/// permission denied, I/O error mid-read). `NotFound` is silently
/// folded into "this slot is empty" per the contract above.
///
/// # Memory
///
/// Reads each file fully into memory before hashing. The four PI files
/// are bounded by editor-friendly sizes (rarely > 100 KiB combined);
/// the function does not stream because SHA-256 over four small files
/// is faster end-to-end with one allocation per file than with a
/// per-chunk update loop.
pub fn pi_files_hash(topic_root: &Path) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest as _, Sha256};
    let mut hasher = Sha256::new();
    for name in PI_FILES {
        let path = topic_root.join(name);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        // Framing: `<filename>:<len-bytes>\0`. The filename is one of the
        // four constants in `PI_FILES`, so it never contains `:` or `\0`;
        // the trailing NUL is the unambiguous separator between frame
        // header and frame body, and between adjacent frames it doubles
        // as the closing delimiter.
        hasher.update(name.as_bytes());
        hasher.update(b":");
        hasher.update(&bytes);
        hasher.update(b"\0");
    }
    let out = hasher.finalize();
    let mut hash = [0u8; 32];
    // INDEX: copy the 32-byte SHA-256 digest into a fixed-size array. The
    // Sha256 output is statically 32 bytes — `GenericArray<u8, U32>` —
    // so the slice copy is bounds-safe by construction.
    hash.copy_from_slice(&out);
    Ok(hash)
}

// ===========================================================================
// Auto-flip rules + signal classification + stall counter (Step 4)
// ===========================================================================

use std::collections::HashMap;

/// Classification of the most recent PI signal observed since the last
/// begin-cycle snapshot.
///
/// Mirrors R01's "PI signal classes" table, amended per the
/// umbod-questions-crud ripple-integrity leaf (D5/D6/D13) to add
/// `QuestionDismissed` as a PI-only peer of `QuestionAnswered`. The
/// first four variants are *resolution-shaped* (count for
/// `needs-pi-review → active` auto-flip and reset the stall counter);
/// the last two are not.
///
/// Explicit `umbod ack` is no longer a signal class: it sets the
/// `pi-reviewed` state synchronously (see [`TopicState::PiReviewed`]),
/// so there is nothing to infer at `umbod next` selection time.
// EXHAUSTIVE: the table is closed in the design plan (as amended by the
// ripple-integrity leaf). Adding a variant would require a
// corresponding row in the design doc and is a protocol-visible change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalClass {
    /// PI filled an `*answer:*` block in QUESTIONS.md.
    QuestionAnswered {
        /// Identifier of the question (e.g. `Q-001`) the PI answered.
        q_id: String,
    },
    /// PI dismissed a question (`*dismissed:*` tombstone signed `— PI,
    /// <date>`). An agent `--withdraw` or an unparseable-actor tombstone
    /// is NOT reported as this variant — see [`detect_question_dismissed`]
    /// — that is the security property the stall brake depends on.
    QuestionDismissed {
        /// Identifier of the question (e.g. `Q-001`) the PI dismissed.
        q_id: String,
    },
    /// PI revised INTENT.md (content-hash diff vs snapshot).
    IntentRevised,
    /// PI appended an INBOX entry tagged `re: cycle-NNN`.
    InboxReCycle {
        /// Cycle number referenced in the INBOX tag.
        cycle: u32,
    },
    /// Free INBOX entry (untagged) — ambient signal, not resolution-shaped.
    Ambient,
    /// No PI signal observed since the snapshot.
    None,
}

impl SignalClass {
    /// Whether this signal counts as resolution-shaped per the design.
    ///
    /// Resolution-shaped signals reactivate `needs-pi-review` and reset
    /// the stall counter; ambient signals do neither.
    #[must_use]
    pub const fn is_resolution_shaped(&self) -> bool {
        matches!(
            self,
            Self::QuestionAnswered { .. }
                | Self::QuestionDismissed { .. }
                | Self::IntentRevised
                | Self::InboxReCycle { .. }
        )
    }
}

/// Abstraction over reading PI-file snapshots taken at begin-cycle.
///
/// Concrete implementation lives in `module_git_ops` (later leaf) and
/// reads `refs/umbod/snapshots/<topic>/<NNN>`. Tests provide an
/// in-memory implementation.
// TRAIT_OBJECT: callers pass `&dyn SnapshotLoader` so the FSM logic in
// this module stays decoupled from `git2`. Static dispatch via a
// generic would force every consumer of [`classify_signal`] to be
// generic; dyn keeps the call-site ergonomic at the cost of one
// virtual call per invocation, which is negligible (classification
// runs at most a handful of times per cycle boundary).
pub trait SnapshotLoader {
    /// Load the four PI files captured at the begin-cycle snapshot for
    /// `(topic, cycle)`.
    ///
    /// Returns a map keyed by file basename (`INTENT.md`, `INBOX.md`,
    /// `QUESTIONS.md`, `STATUS.md`) with each file's bytes. Missing
    /// files are represented as absent keys (NOT empty values), so the
    /// caller can distinguish "snapshot did not contain this file" from
    /// "snapshot contained an empty file".
    ///
    /// # Errors
    ///
    /// Implementations should propagate I/O / git failures verbatim
    /// via `anyhow::Error`.
    fn load_snapshot(&self, topic: &str, cycle: u32) -> anyhow::Result<HashMap<String, Vec<u8>>>;
}

/// Stall-counter file location: `<topic_root>/.umbod/counter`.
fn counter_path(topic_root: &Path) -> std::path::PathBuf {
    topic_root.join(".umbod").join("counter")
}

/// Read the stall counter for the topic at `topic_root`. A missing file
/// is treated as `0`.
///
/// # Errors
///
/// Returns [`std::io::Error`] for any non-`NotFound` I/O failure, or a
/// fresh `InvalidData` error when the file exists but does not contain
/// a base-10 `u32`.
pub fn read_stall_counter(topic_root: &Path) -> std::io::Result<u32> {
    let path = counter_path(topic_root);
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    raw.trim().parse::<u32>().map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid stall counter at {}: {e}", path.display()),
        )
    })
}

/// Write `bytes` to `path` atomically, creating the parent directory if
/// missing.
fn write_sidecar_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    crate::fs_util::write_atomic(path, bytes)
}

/// Write the stall counter atomically (temp-file + rename).
///
/// Creates the `.umbod/` parent directory if missing.
///
/// # Errors
///
/// Returns [`std::io::Error`] for any I/O failure during directory
/// create, write, or rename.
pub fn write_stall_counter(topic_root: &Path, value: u32) -> std::io::Result<()> {
    write_sidecar_atomic(&counter_path(topic_root), value.to_string().as_bytes())
}

/// Staged-counter file location: `<topic_root>/.umbod/counter.pending`.
fn pending_counter_path(topic_root: &Path) -> std::path::PathBuf {
    topic_root.join(".umbod").join("counter.pending")
}

/// Record, without applying it, the stall-counter value that closing
/// `cycle` implies.
///
/// `finish-cycle` computes the new counter before it knows the cycle will
/// close, so it must not write the counter file then: a close commit that
/// fails and is retried would count the same cycle twice. It stages the
/// value here instead, and [`apply_staged_stall_counter`] writes it once
/// the cycle is sealed. The staged value survives a crash between the
/// close commit and that step, which is what lets a later run persist it.
///
/// A later call overwrites an earlier one, so each retry of an unclosed
/// cycle stages the value computed from the (unchanged) counter file.
///
/// # Errors
///
/// Returns [`std::io::Error`] for any I/O failure writing the file.
pub fn stage_stall_counter(topic_root: &Path, cycle: u32, value: u32) -> std::io::Result<()> {
    write_sidecar_atomic(
        &pending_counter_path(topic_root),
        format!("{cycle} {value}\n").as_bytes(),
    )
}

/// Persist the value staged for `cycle` by [`stage_stall_counter`], if
/// any, and clear the staging file. Returns the persisted value, or
/// `None` when nothing was staged for that cycle (the counter was
/// already persisted, or the cycle was closed by a version that did not
/// stage). A value staged for a different cycle is left alone.
///
/// Idempotent: the counter file is overwritten with the staged value, not
/// incremented, so a run that dies between the write and the cleanup and
/// is repeated lands on the same counter.
///
/// # Errors
///
/// Returns [`std::io::Error`] for a non-`NotFound` I/O failure, or an
/// `InvalidData` error when the staging file is not `<cycle> <value>`.
pub fn apply_staged_stall_counter(topic_root: &Path, cycle: u32) -> std::io::Result<Option<u32>> {
    let path = pending_counter_path(topic_root);
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid staged stall counter at {}", path.display()),
        )
    };
    let mut fields = raw.split_whitespace();
    let staged_cycle: u32 = fields
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let value: u32 = fields
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    if staged_cycle != cycle {
        return Ok(None);
    }
    write_stall_counter(topic_root, value)?;
    fs::remove_file(&path)?;
    Ok(Some(value))
}

/// Increment the persisted stall counter by one and return the new value.
///
/// # Errors
///
/// See [`read_stall_counter`] / [`write_stall_counter`].
pub fn increment_stall_counter(topic_root: &Path) -> std::io::Result<u32> {
    let cur = read_stall_counter(topic_root)?;
    let next = cur.saturating_add(1);
    write_stall_counter(topic_root, next)?;
    Ok(next)
}

/// Reset the persisted stall counter to zero, and discard any value
/// staged by [`stage_stall_counter`].
///
/// The reset is the PI's statement that the counter starts over (`umbod
/// ack`). A value staged before it describes the counter as it stood
/// then; applying it afterwards would undo the reset.
///
/// # Errors
///
/// See [`write_stall_counter`]; also any non-`NotFound` failure removing
/// the staging file.
pub fn reset_stall_counter(topic_root: &Path) -> std::io::Result<()> {
    write_stall_counter(topic_root, 0)?;
    match fs::remove_file(pending_counter_path(topic_root)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Locate the highest-numbered cycle directory under `topic_root/cycles/`.
/// Returns `None` if the directory is absent or contains no `cycle-NNN/`
/// children.
fn last_cycle_number(topic_root: &Path) -> Option<u32> {
    let cycles_dir = topic_root.join("cycles");
    let entries = fs::read_dir(&cycles_dir).ok()?;
    let mut best: Option<u32> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        // BORROW: `name` is an `OsString`; convert to `&str` once here.
        // Non-UTF-8 directory names are skipped — the protocol guarantees
        // ASCII `cycle-NNN` slugs.
        let Some(s) = name.to_str() else { continue };
        let Some(num_str) = s.strip_prefix("cycle-") else {
            continue;
        };
        let Ok(n) = num_str.parse::<u32>() else {
            continue;
        };
        if best.is_none_or(|b| n > b) {
            best = Some(n);
        }
    }
    best
}

/// Compare current PI files in `topic_root` against the snapshot loaded
/// for `(topic, last_cycle)` and return the dominant signal class.
///
/// Detection order (first match wins):
/// 1. INBOX entry matching `^re: cycle-\d+`.
/// 2. New non-empty `*answer:*` block in QUESTIONS.md.
/// 3. New PI-signed `*dismissed:*` tombstone in QUESTIONS.md (an agent
///    `--withdraw` or an unparseable-actor tombstone does not match).
/// 4. INTENT.md content-hash differs from snapshot.
/// 5. Any other diff in INBOX.md → `Ambient`.
/// 6. No diff anywhere → `None`.
///
/// Explicit `umbod ack` is not classified here: it sets the `pi-reviewed`
/// state synchronously rather than leaving a signal to be inferred.
///
/// # Errors
///
/// - I/O errors propagated from `fs::read` of the live PI files.
/// - `anyhow::Error` from `snapshot_loader.load_snapshot`.
pub fn classify_signal(
    topic_root: &Path,
    topic: &str,
    snapshot_loader: &dyn SnapshotLoader,
) -> anyhow::Result<SignalClass> {
    // Resolve snapshot. If no prior cycle exists there is no baseline
    // to compare against — treat as `None`.
    let Some(last_cycle) = last_cycle_number(topic_root) else {
        return Ok(SignalClass::None);
    };
    let snapshot = snapshot_loader.load_snapshot(topic, last_cycle)?;

    let live = read_pi_files_or_empty(topic_root)?;

    // Rule 1: INBOX `re: cycle-NNN` entry that wasn't in the snapshot.
    if let Some(cycle) = detect_inbox_re_cycle(snapshot.get("INBOX.md"), live.get("INBOX.md")) {
        return Ok(SignalClass::InboxReCycle { cycle });
    }

    // Rule 2: newly-non-empty *answer:* block in QUESTIONS.md.
    if let Some(q_id) =
        detect_question_answered(snapshot.get("QUESTIONS.md"), live.get("QUESTIONS.md"))
    {
        return Ok(SignalClass::QuestionAnswered { q_id });
    }

    // Rule 3: new PI-signed *dismissed:* tombstone in QUESTIONS.md. An
    // agent withdrawal or an unparseable-actor tombstone is excluded
    // inside `detect_question_dismissed` — only a PI signature is
    // resolution-shaped.
    if let Some(q_id) =
        detect_question_dismissed(snapshot.get("QUESTIONS.md"), live.get("QUESTIONS.md"))
    {
        return Ok(SignalClass::QuestionDismissed { q_id });
    }

    // Rule 4: INTENT.md content changed.
    if snapshot.get("INTENT.md").map(Vec::as_slice).unwrap_or(&[])
        != live.get("INTENT.md").map(Vec::as_slice).unwrap_or(&[])
    {
        return Ok(SignalClass::IntentRevised);
    }

    // Rule 5: INBOX changed but not as `re: cycle-`.
    if snapshot.get("INBOX.md").map(Vec::as_slice).unwrap_or(&[])
        != live.get("INBOX.md").map(Vec::as_slice).unwrap_or(&[])
    {
        return Ok(SignalClass::Ambient);
    }

    Ok(SignalClass::None)
}

/// Read the four PI files at `topic_root` into a map keyed by basename.
/// Missing files become absent keys (parallel to `SnapshotLoader::load_snapshot`).
fn read_pi_files_or_empty(topic_root: &Path) -> std::io::Result<HashMap<String, Vec<u8>>> {
    let mut out = HashMap::with_capacity(PI_FILES.len());
    for name in PI_FILES {
        match fs::read(topic_root.join(name)) {
            Ok(bytes) => {
                out.insert(name.to_owned(), bytes);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Inspect live INBOX vs snapshot INBOX; if a new line matches
/// `^re: cycle-(\d+)`, return the captured cycle number.
fn detect_inbox_re_cycle(snapshot: Option<&Vec<u8>>, live: Option<&Vec<u8>>) -> Option<u32> {
    let live_str = std::str::from_utf8(live?.as_slice()).ok()?;
    let snap_str = snapshot
        .and_then(|b| std::str::from_utf8(b.as_slice()).ok())
        .unwrap_or("");
    let re = regex::Regex::new(r"(?m)^re:\s*cycle-(\d+)").ok()?;
    for cap in re.captures_iter(live_str) {
        let whole_line = cap.get(0)?.as_str();
        // Was this exact line already present in the snapshot? If yes,
        // it's not a new signal.
        if !snap_str.contains(whole_line) {
            // CAST: `u32::MAX` as cycle number is implausible (cycles are
            // monotone and small); on parse failure we skip the entry.
            if let Ok(n) = cap.get(1)?.as_str().parse::<u32>() {
                return Some(n);
            }
        }
    }
    None
}

/// Inspect live QUESTIONS vs snapshot QUESTIONS; if any question has a
/// non-empty `*answer:*` block in the live file but did not in the
/// snapshot, return the question's ID.
///
/// Defers to [`crate::questions::parse_questions_from_str`] for the
/// canonical parse. Malformed inputs are treated as "no signal" — the
/// `validate` module surfaces malformation as a separate user-facing
/// warning, so silently best-effort'ing the auto-flip path keeps the
/// FSM monotone.
fn detect_question_answered(
    snapshot: Option<&Vec<u8>>,
    live: Option<&Vec<u8>>,
) -> Option<String> {
    use crate::questions::parse_questions_from_str;
    let live_str = std::str::from_utf8(live?.as_slice()).ok()?;
    let snap_str = snapshot
        .and_then(|b| std::str::from_utf8(b.as_slice()).ok())
        .unwrap_or("");
    let live_qs = parse_questions_from_str(Path::new("<live>"), live_str).ok()?;
    let snap_qs = parse_questions_from_str(Path::new("<snapshot>"), snap_str).unwrap_or_default();
    // Keyed off `answer.is_some()`, NOT `is_open()`/`status()`: under the
    // 3-way status a dismissed-but-unanswered question has `is_open() ==
    // false` and would otherwise fall through this loop and be reported
    // as a fresh answer — a bare dismissal (either actor) is not an
    // answer, and must not be resolution-shaped.
    let snap_answered: HashMap<&str, bool> = snap_qs
        .iter()
        .map(|q| (q.id.as_str(), q.answer.is_some()))
        .collect();
    for q in live_qs {
        if q.answer.is_none() {
            continue;
        }
        // Live answer is non-empty. Unanswered in snapshot (or absent) →
        // fresh answer → resolution-shaped signal.
        if !snap_answered.get(q.id.as_str()).copied().unwrap_or(false) {
            return Some(q.id);
        }
    }
    None
}

/// Inspect live QUESTIONS vs snapshot QUESTIONS; if any question gained a
/// `*dismissed:*` tombstone since the snapshot AND that tombstone's
/// signature parses as [`crate::questions::DismissActor::Pi`], return
/// the question's ID.
///
/// An agent `--withdraw` (`actor == Some(DismissActor::Agent)`) or an
/// unparseable signature suffix (`actor == None`) is deliberately NOT
/// reported here — conflating either with a PI dismissal would let an
/// agent (or a malformed tombstone) reset the stall counter, defeating
/// the stall brake exactly the way the `detect_question_answered` bug
/// this leaf fixes did. This is the security property the whole
/// stall-brake correctness fix depends on.
fn detect_question_dismissed(
    snapshot: Option<&Vec<u8>>,
    live: Option<&Vec<u8>>,
) -> Option<String> {
    use crate::questions::{parse_questions_from_str, DismissActor};
    let live_str = std::str::from_utf8(live?.as_slice()).ok()?;
    let snap_str = snapshot
        .and_then(|b| std::str::from_utf8(b.as_slice()).ok())
        .unwrap_or("");
    let live_qs = parse_questions_from_str(Path::new("<live>"), live_str).ok()?;
    let snap_qs = parse_questions_from_str(Path::new("<snapshot>"), snap_str).unwrap_or_default();
    let snap_dismissed: HashMap<&str, bool> = snap_qs
        .iter()
        .map(|q| (q.id.as_str(), q.dismissed.is_some()))
        .collect();
    for q in live_qs {
        let Some(dismissal) = q.dismissed.as_ref() else {
            continue;
        };
        if dismissal.actor != Some(DismissActor::Pi) {
            continue;
        }
        // Live tombstone is PI-signed. Not dismissed in snapshot (or
        // absent) → fresh PI dismissal → resolution-shaped signal.
        if !snap_dismissed.get(q.id.as_str()).copied().unwrap_or(false) {
            return Some(q.id);
        }
    }
    None
}

/// Count open questions in a `QUESTIONS.md`-shaped file under `topic_root`,
/// regardless of priority.
///
/// A question is open iff its `*answer:*` block is empty (whitespace-only)
/// per [`crate::questions::Question::is_open`]. Missing file → zero.
///
/// This function is a thin shim that delegates to
/// [`crate::questions::count_open_at`]; the strict parser lives in the
/// `questions` module per the module split done in the leaf task. Kept
/// here only to preserve the existing `state::count_open_questions`
/// public API consumed by the auto-flip integration tests.
///
/// FSM-driving callers should prefer [`count_open_hard_questions`]
/// instead — only hard open questions gate the topic state, so the
/// unrestricted count over-counts soft steering questions and would
/// keep a topic blocked indefinitely.
///
/// # Errors
///
/// Returns [`std::io::Error`] for any non-`NotFound` read failure or
/// any strict-parse failure (mapped to `InvalidData`).
pub fn count_open_questions(topic_root: &Path) -> std::io::Result<usize> {
    let path = topic_root.join("QUESTIONS.md");
    match crate::questions::count_open_at(&path) {
        Ok(n) => Ok(n),
        Err(crate::questions::QuestionsError::Io { source, .. }) => Err(source),
        Err(other) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid QUESTIONS.md at {}: {other}", path.display()),
        )),
    }
}

/// Count *hard* open questions in `QUESTIONS.md` under `topic_root`.
///
/// This is the predicate `umbod next`/`show`/`questions` evaluate at
/// read time to decide whether a topic should be *rendered* `blocked` —
/// a derived overlay on top of whatever [`TopicState`] is actually
/// persisted, never a state transition:
///
/// - Count `>= 1` → the topic is excluded from `umbod next` selection
///   with reason `` blocked: N open hard question(s) `` and rendered
///   with the `blocked` accent.
/// - Count `0` → the overlay lifts on the very next read; there is no
///   PI "unblock" verb, and nothing is written back to `STATUS.md`.
///
/// Soft open questions surface in `umbod questions` but
/// are deliberately excluded from this count: a soft question records
/// a steering question without halting the cycle. Legacy questions
/// authored before the priority field existed parse as
/// [`crate::questions::QuestionPriority::Hard`] (the `Default` impl) so
/// they continue to gate the FSM.
///
/// Missing file → zero.
///
/// # Errors
///
/// Returns [`std::io::Error`] for any non-`NotFound` read failure or
/// any strict-parse failure (mapped to `InvalidData`).
pub fn count_open_hard_questions(topic_root: &Path) -> std::io::Result<usize> {
    let path = topic_root.join("QUESTIONS.md");
    match crate::questions::count_open_hard_at(&path) {
        Ok(n) => Ok(n),
        Err(crate::questions::QuestionsError::Io { source, .. }) => Err(source),
        Err(other) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid QUESTIONS.md at {}: {other}", path.display()),
        )),
    }
}

