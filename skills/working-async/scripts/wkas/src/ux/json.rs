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
use serde_json::{json, Value};

use crate::cli::OutputMode;
use crate::ux::color::{paint_accent_glyph, paint_field, ColorConfig};
use crate::ux::render::doc::{Field, Severity};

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

/// The gutter bar glyph (U+258F LEFT ONE EIGHTH BLOCK), matching the
/// human renderer's `GUTTER_GLYPH` constant.
const GUTTER_GLYPH: &str = "▏";

/// Format a mutating-command success summary as a single line.
///
/// - [`OutputMode::Json`] → single-line compact [`OkEnvelope`] (UNCHANGED).
/// - [`OutputMode::Human`] → green gutter `▏ ` (via `Severity::Ok` accent)
///   followed by `<verb_object>: <details_human>` (no `✓` glyph).
///   When `transition` is `Some((from, to))` the `details_human` string is
///   replaced by `<from_coloured> → <to_coloured>` so state/priority words
///   carry their canonical colour.
/// - [`OutputMode::Llm`] → terse plain `<verb_object>: <details_human>`
///   (no gutter, no colour).
///
/// `details_human` is the human/LLM-form details string (whatever the
/// handler wants to surface after the colon). `details_json` is the
/// structured payload that goes into [`OkEnvelope::details`]. Keeping
/// the two formats separate lets the human form stay visually compact
/// while the JSON form preserves rich structure.
///
/// `transition` is an optional pair of typed [`Field`] values representing
/// the `(from, to)` endpoints of a state-change or priority-change
/// operation. When `Some`, the human renderer paints each endpoint via
/// [`paint_field`] and joins them with a plain ` → `. Ignored by the JSON
/// and LLM branches (they use `details_human` / `details_json` directly).
#[must_use]
pub fn render_summary(
    command: &str,
    topic: Option<&str>,
    verb_object: &str,
    details_human: &str,
    details_json: Value,
    mode: OutputMode,
    color: &ColorConfig,
    transition: Option<(&Field, &Field)>,
) -> String {
    match mode {
        OutputMode::Json => {
            let env = match topic {
                Some(t) => OkEnvelope::new(command, t, details_json),
                None => OkEnvelope::for_global(command, details_json),
            };
            env.to_line()
        }
        OutputMode::Human => {
            // Green gutter via Severity::Ok accent (colour authority: ux::color).
            let accent = Field::Severity {
                text: String::new(),
                severity: Severity::Ok,
            };
            let gutter = paint_accent_glyph(&accent, GUTTER_GLYPH, color);
            // When a typed transition is provided, colour the endpoints.
            let details = if let Some((from, to)) = transition {
                format!("{} → {}", paint_field(from, color), paint_field(to, color))
            } else {
                details_human.to_owned()
            };
            if details.is_empty() {
                format!("{gutter} {verb_object}")
            } else {
                format!("{gutter} {verb_object}: {details}")
            }
        }
        OutputMode::Llm => {
            // Terse plain — no gutter, no colour. LLM consumers parse
            // structured output; the gutter and ANSI escapes waste tokens.
            if details_human.is_empty() {
                verb_object.to_owned()
            } else {
                format!("{verb_object}: {details_human}")
            }
        }
    }
}

/// Convenience: build a `Value` for the common
/// `{ "from": "...", "to": "..." }` state-change details payload used
/// by `pause`, `resume`, `reopen`, `close`, and `priority`.
#[must_use]
pub fn from_to_value(from: &str, to: &str) -> Value {
    json!({ "from": from, "to": to })
}
