//! `UmbodError` — the umbod error taxonomy with stable codes and exit codes.
//!
//! Step 3 of the `cmd_ux_polish` leaf. The taxonomy is intentionally
//! coarse: each variant covers one *category* of failure (schema,
//! conflict, not-found, …) and carries the human-readable detail as a
//! free-form `String`. The code (`E_SCHEMA`, …) and exit code
//! (`1..=15`) are stable identifiers that scripts can branch on
//! without parsing English prose.
//!
//! `main.rs` catches a top-level [`anyhow::Error`] and inspects its
//! chain for a [`UmbodError`] via [`anyhow::Error::downcast_ref`]; if
//! found, that variant's `code()` and `exit_code()` drive the formatted
//! stderr line and the process exit. Otherwise we fall back to a
//! generic `E_INTERNAL` envelope.
//!
//! Per the leaf spec, the human-format prefix is always
//! `umbod: error[<code>]: <message>`. JSON mode emits the
//! [`crate::ux::json::ErrEnvelope`] form.

use thiserror::Error;

/// Closed taxonomy of `umbod` failure categories.
///
/// Each variant is paired with one stable error code (returned by
/// [`Self::code`]) and one exit code in `1..=15` (returned by
/// [`Self::exit_code`]). The codes themselves are part of the public
/// CLI contract — scripts that branch on them must not be silently
/// renamed.
// EXHAUSTIVE: the failure taxonomy is fixed by the design plan. Adding
// a new variant means defining a new stable code + exit code, which is
// a deliberate UX change, not a forward-compat extension point.
#[derive(Debug, Error)]
pub enum UmbodError {
    /// STATUS / INTENT / HANDOFF frontmatter failed schema validation.
    #[error("{0}")]
    SchemaInvalid(String),

    /// Two writers raced on the same INBOX / QUESTIONS file, or a
    /// libgit2 ref-update raced.
    #[error("{0}")]
    Conflict(String),

    /// Topic / cycle / file the caller named does not exist.
    #[error("{0}")]
    NotFound(String),

    /// PI edited a file under the LLM's lock window (or vice versa).
    #[error("{0}")]
    ConcurrentEdit(String),

    /// Underlying I/O failure (read, write, fsync, lock acquire).
    #[error("{0}")]
    IoError(String),

    /// Handler refused on policy grounds (FSM-illegal transition,
    /// confirm-required, dirty worktree, …).
    #[error("{0}")]
    Refused(String),

    /// Validation surfaced unrepaired violations under `umbod validate`
    /// (no `--fix`).
    #[error("{0}")]
    ValidationFailed(String),

    /// CLI surface rejected the argument set (e.g. a slug failing the
    /// regex, a numeric flag out of range).
    #[error("{0}")]
    InvalidArgument(String),

    /// Catch-all for unexpected failures whose category does not match
    /// any of the above. Maps to `E_INTERNAL` / exit code 15.
    #[error("{0}")]
    Internal(String),
}

impl UmbodError {
    /// Stable string code, e.g. `"E_SCHEMA"`.
    ///
    /// Used by both the human formatter (`umbod: error[<code>]: ...`)
    /// and the JSON envelope ([`crate::ux::json::ErrEnvelope::code`]).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::SchemaInvalid(_) => "E_SCHEMA",
            Self::Conflict(_) => "E_CONFLICT",
            Self::NotFound(_) => "E_NOTFOUND",
            Self::ConcurrentEdit(_) => "E_CONCURRENT",
            Self::IoError(_) => "E_IO",
            Self::Refused(_) => "E_REFUSED",
            Self::ValidationFailed(_) => "E_VALIDATION",
            Self::InvalidArgument(_) => "E_ARGUMENT",
            Self::Internal(_) => "E_INTERNAL",
        }
    }

    /// Process exit code in `1..=15`. Hard-coded so scripts can `case`
    /// on the value without re-deriving it from the string code.
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::SchemaInvalid(_) => 2,
            Self::Conflict(_) => 3,
            Self::NotFound(_) => 4,
            Self::ConcurrentEdit(_) => 5,
            Self::IoError(_) => 6,
            Self::Refused(_) => 7,
            Self::ValidationFailed(_) => 1,
            Self::InvalidArgument(_) => 8,
            Self::Internal(_) => 15,
        }
    }
}
