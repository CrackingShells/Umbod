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

    /// `umbod validate` reported at least one violation.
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

// ---------------------------------------------------------------------------
// Error taxonomy conversions
// ---------------------------------------------------------------------------
//
// One mapping seam per domain error enum, all living here rather than in
// the domain modules themselves: `crate::state`, `crate::topics` and
// `crate::validate` are deliberately UX-agnostic and import neither
// `crate::ux::error` nor `anyhow`. Pointing the `From` impls at those
// enums from here keeps the dependency arrow pointing down (UX depends on
// domain, not the reverse) without creating a cycle.
//
// NOTE: `?` on a `Result<_, StatusError>` inside a handler that returns
// `anyhow::Result<T>` resolves anyhow's blanket `From<E> for
// anyhow::Error`, NOT this impl. A call site must write
// `.map_err(UmbodError::from)?` to opt into this taxonomy. That is
// intentional: the exit code is part of the CLI's public contract, so
// the choice to route through it stays visible in the diff instead of
// happening implicitly.

impl From<crate::state::StatusError> for UmbodError {
    fn from(err: crate::state::StatusError) -> Self {
        use crate::state::StatusError;
        // EXHAUSTIVE: every StatusError variant is mapped below. An `Io`
        // whose underlying error is `ErrorKind::NotFound` means the named
        // topic's STATUS.md does not exist, i.e. the topic itself does not
        // exist — that's `NotFound`, not a generic I/O failure. Every other
        // `Io` kind (permission denied, …) and all four malformed-file
        // variants complete what `f690266` left partial: that commit
        // mapped only `Io` + `NotFound`, leaving malformed frontmatter on
        // exit 15 despite `SchemaInvalid`'s own doc comment being written
        // for exactly this case.
        match err {
            StatusError::Io { path, source } => {
                if source.kind() == std::io::ErrorKind::NotFound {
                    Self::NotFound(format!("topic not found: no STATUS.md at `{path}`"))
                } else {
                    Self::IoError(format!("I/O error on {path}: {source}"))
                }
            }
            StatusError::MissingFrontmatter { .. }
            | StatusError::UnterminatedFrontmatter { .. }
            | StatusError::Yaml { .. }
            | StatusError::Schema { .. } => Self::SchemaInvalid(err.to_string()),
        }
    }
}

impl From<crate::topics::TopicsError> for UmbodError {
    fn from(err: crate::topics::TopicsError) -> Self {
        use crate::topics::TopicsError;
        // EXHAUSTIVE: every TopicsError variant is mapped below.
        // `StatusParse` delegates to `From<StatusError>` above rather than
        // restating its five-variant match here — that duplication is
        // exactly the drift this campaign exists to remove.
        match err {
            TopicsError::ThreadsRootMissing { project_root } => {
                Self::NotFound(format!("__threads__/ not found under {project_root}"))
            }
            TopicsError::Io { path, source } => {
                Self::IoError(format!("I/O error on {path}: {source}"))
            }
            TopicsError::StatusParse(e) => e.into(),
            // Unknown `--id` names the key so the caller can correct it
            // (E_NOTFOUND/4, same category as an unknown topic slug).
            TopicsError::EntryKeyNotFound { key } => {
                Self::NotFound(format!("INBOX entry key `{key}` not found"))
            }
            // Same text and category the removed `shared::find_topic`
            // produced for an unknown slug.
            TopicsError::TopicNotFound { slug } => {
                Self::NotFound(format!("topic `{slug}` not found under __threads__/"))
            }
        }
    }
}

impl From<crate::inbox::InboxError> for UmbodError {
    fn from(err: crate::inbox::InboxError) -> Self {
        use crate::inbox::InboxError;
        // EXHAUSTIVE: every InboxError variant is mapped below.
        match err {
            // Unknown `--id` names the key so the caller can correct it
            // (E_NOTFOUND/4, same category as an unknown topic slug).
            InboxError::KeyNotFound { key } => {
                Self::NotFound(format!("INBOX entry key `{key}` not found"))
            }
            InboxError::Io { path, source } => {
                Self::IoError(format!("I/O error on {path}: {source}"))
            }
        }
    }
}

impl From<crate::validate::ValidateError> for UmbodError {
    fn from(err: crate::validate::ValidateError) -> Self {
        use crate::validate::ValidateError;
        // EXHAUSTIVE: every ValidateError variant is mapped below.
        // `Enumerate` delegates to `From<TopicsError>` above; `Io` follows
        // the same plain-I/O rule used for `TopicsError::Io`.
        match err {
            ValidateError::Enumerate(e) => e.into(),
            ValidateError::Io { path, source } => {
                Self::IoError(format!("I/O error on {path}: {source}"))
            }
        }
    }
}

impl From<crate::matcher::TopicMatchError> for UmbodError {
    fn from(err: crate::matcher::TopicMatchError) -> Self {
        use crate::matcher::TopicMatchError;
        // EXHAUSTIVE: every TopicMatchError variant is mapped below. Both
        // arms use `err.to_string()` rather than hand-formatting: the
        // type's own `Display` already lists the pattern (and, for
        // `Ambiguous`, every candidate), so re-deriving that text at each
        // call site risks drifting from it. `NoMatch` is a lookup failure
        // (`NotFound`); `Ambiguous` is a policy refusal — the caller must
        // disambiguate — unified on `Refused` across `umbod ask` and
        // `umbod answer` (previously `ask.rs` alone mapped it to
        // `InvalidArgument`, an accidental divergence between two
        // near-identical private mappers, not a deliberate difference in
        // policy).
        match err {
            TopicMatchError::NoMatch(_) => Self::NotFound(err.to_string()),
            TopicMatchError::Ambiguous { .. } => Self::Refused(err.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StatusError;
    use crate::topics::TopicsError;
    use crate::validate::ValidateError;
    use std::io;

    #[test]
    fn status_io_notfound_maps_to_notfound() {
        let err = StatusError::Io {
            path: "__threads__/foo/STATUS.md".to_string(),
            source: io::Error::new(io::ErrorKind::NotFound, "no such file or directory"),
        };
        let mapped: UmbodError = err.into();
        assert!(matches!(mapped, UmbodError::NotFound(_)));
        let msg = mapped.to_string();
        assert!(
            msg.contains("__threads__/foo/STATUS.md"),
            "NotFound message must still name the path, got: {msg}"
        );
    }

    #[test]
    fn status_io_other_maps_to_ioerror() {
        let err = StatusError::Io {
            path: "__threads__/foo/STATUS.md".to_string(),
            source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
        };
        let mapped: UmbodError = err.into();
        assert!(matches!(mapped, UmbodError::IoError(_)));
    }

    #[test]
    fn status_malformed_variants_map_to_schema_invalid() {
        let variants = vec![
            StatusError::MissingFrontmatter {
                path: "a/STATUS.md".to_string(),
            },
            StatusError::UnterminatedFrontmatter {
                path: "b/STATUS.md".to_string(),
            },
            StatusError::Yaml {
                path: "c/STATUS.md".to_string(),
                source: serde_yaml::from_str::<()>("[").unwrap_err(),
            },
            StatusError::Schema {
                path: "d/STATUS.md".to_string(),
                message: "topic field is empty".to_string(),
            },
        ];
        for variant in variants {
            let mapped: UmbodError = variant.into();
            assert!(
                matches!(mapped, UmbodError::SchemaInvalid(_)),
                "expected SchemaInvalid, got: {mapped:?}"
            );
        }
    }

    #[test]
    fn topics_threads_root_missing_maps_to_notfound() {
        let err = TopicsError::ThreadsRootMissing {
            project_root: "/tmp/proj".to_string(),
        };
        let mapped: UmbodError = err.into();
        assert!(matches!(mapped, UmbodError::NotFound(_)));
    }

    #[test]
    fn topics_status_parse_delegates_to_status_mapping() {
        let status_err = StatusError::Io {
            path: "__threads__/foo/STATUS.md".to_string(),
            source: io::Error::new(io::ErrorKind::NotFound, "no such file or directory"),
        };
        let err = TopicsError::StatusParse(status_err);
        let mapped: UmbodError = err.into();
        assert!(
            matches!(mapped, UmbodError::NotFound(_)),
            "StatusParse must delegate to the StatusError mapping, got: {mapped:?}"
        );
    }

    #[test]
    fn validate_enumerate_delegates_to_topics_mapping() {
        let topics_err = TopicsError::ThreadsRootMissing {
            project_root: "/tmp/proj".to_string(),
        };
        let err = ValidateError::Enumerate(topics_err);
        let mapped: UmbodError = err.into();
        assert!(
            matches!(mapped, UmbodError::NotFound(_)),
            "Enumerate must delegate to the TopicsError mapping, got: {mapped:?}"
        );
    }
}
