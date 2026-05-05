//! Shared response envelopes and helpers for `--json` output.
//!
//! Read commands serialise their per-command structured payloads
//! directly via [`serde_json`]; this module only carries the
//! cross-cutting envelopes used by mutating-command success summaries
//! and by the error formatter.
//!
//! Schema (mutating-command success):
//!
//! ```json
//! { "ok": true, "command": "init", "topic": "...", "details": { ... } }
//! ```
//!
//! Schema (error):
//!
//! ```json
//! { "ok": false, "code": "E_SCHEMA", "error": "..." }
//! ```
//!
//! Both envelopes are emitted as a single line of compact JSON so
//! consumers can `read | parse_json` without buffering.

use serde::Serialize;
use serde_json::Value;

/// Mutating-command success envelope.
///
/// `details` is a free-form JSON value so each handler can attach the
/// fields most useful to its consumer (e.g. `init` includes `branch`
/// and `worktree`; `priority` includes `from` and `to`).
#[derive(Debug, Clone, Serialize)]
pub struct OkEnvelope<'a> {
    /// Always `true` for the success branch — the field is present so
    /// consumers can discriminate against the error envelope without a
    /// schema lookup.
    pub ok: bool,
    /// Subcommand name (kebab-case), e.g. `"init"` or `"begin-cycle"`.
    pub command: &'a str,
    /// Topic slug touched by the command. `None` for cross-topic
    /// commands (`validate`, `wake --dry-run`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<&'a str>,
    /// Free-form per-command payload.
    pub details: Value,
}

impl<'a> OkEnvelope<'a> {
    /// Build a fully-populated envelope for a topic-scoped command.
    #[must_use]
    pub const fn new(command: &'a str, topic: &'a str, details: Value) -> Self {
        Self {
            ok: true,
            command,
            topic: Some(topic),
            details,
        }
    }

    /// Build an envelope for a cross-topic command (no topic field).
    #[must_use]
    pub const fn for_global(command: &'a str, details: Value) -> Self {
        Self {
            ok: true,
            command,
            topic: None,
            details,
        }
    }

    /// Render the envelope as a single line of compact JSON.
    ///
    /// Returns the literal `{"ok":true,...}` form preferred by
    /// shell pipelines. The `unwrap_or_else` fallback is unreachable
    /// for any closed schema — `serde_json::to_string` only fails on
    /// non-string keys, which our envelope cannot construct.
    #[must_use]
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// Error envelope counterpart to [`OkEnvelope`].
#[derive(Debug, Clone, Serialize)]
pub struct ErrEnvelope<'a> {
    /// Always `false`. See [`OkEnvelope::ok`] for rationale.
    pub ok: bool,
    /// Stable error code (e.g. `"E_SCHEMA"`).
    pub code: &'a str,
    /// Human-readable message — what the human-mode formatter would
    /// print after `wkas: error[<code>]: `.
    pub error: String,
}

impl<'a> ErrEnvelope<'a> {
    /// Build an error envelope.
    #[must_use]
    pub const fn new(code: &'a str, error: String) -> Self {
        Self {
            ok: false,
            code,
            error,
        }
    }

    /// Render as a single line of compact JSON.
    #[must_use]
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }
}
