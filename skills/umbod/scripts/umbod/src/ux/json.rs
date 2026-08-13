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
use crate::ux::text::truncate_cell;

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
    /// commands (e.g. `validate`, `status`).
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
    /// print after `umbod: error[<code>]: `.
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

/// Arguments bundle for [`render_summary`].
///
/// Grouping the per-call arguments into a struct keeps the call-site
/// readable and stays within Clippy's `too_many_arguments` limit.
pub struct SummaryArgs<'a> {
    /// Subcommand name (kebab-case), forwarded to [`OkEnvelope::command`].
    pub command: &'a str,
    /// Topic slug, forwarded to [`OkEnvelope::topic`]. `None` for
    /// cross-topic commands.
    pub topic: Option<&'a str>,
    /// Short human/LLM label: `"<verb> <object>"`, e.g. `"init topic foo"`.
    pub verb_object: &'a str,
    /// Human/LLM-form details string rendered after the colon.
    pub details_human: &'a str,
    /// Structured JSON payload for the [`OkEnvelope::details`] field.
    pub details_json: Value,
    /// Output mode, determines which branch of the formatter fires.
    pub mode: OutputMode,
    /// Colour configuration. Pass [`ColorConfig::disabled()`] in tests.
    pub color: &'a ColorConfig,
    /// Optional typed `(from, to)` pair for state/priority/question-status
    /// transitions. When `Some`, both the human and LLM branches render
    /// `<from> → <to>` (human: coloured via [`paint_field`]; LLM: plain,
    /// via a disabled [`ColorConfig`]) and COMPOSE it with
    /// `details_human` — see [`compose_details`]. Ignored by the JSON
    /// branch, which reads `details_json` only.
    pub transition: Option<(&'a Field, &'a Field)>,
    /// Optional cap (in characters) on `details_human` for the
    /// **human** branch only, applied via [`crate::ux::text::truncate_cell`]
    /// before composing with `transition`.
    ///
    /// Canon (`__canons__/wkas-output-ux/00-guidelines_v0.md` line 222):
    /// machine faces always emit full text, so the JSON and LLM branches
    /// ignore this field entirely — `details_json` and the LLM-branch
    /// `details_human` composition are untouched by it. `None` (every
    /// pre-v0.8.1-patch caller) reproduces the old uncapped behaviour
    /// exactly. Only mutation verbs whose `detail` can carry a full
    /// answer/prompt body (`answer`, `ask`'s revise/withdraw path) pass
    /// `Some(HumanRenderer::DEFAULT_MAX_COL_WIDTH)` — a blanket cap here
    /// would silently truncate `pause`/`resume`/`reopen`/`close`/
    /// `priority`'s human output too, which this release does not touch.
    pub details_cap: Option<usize>,
}

/// Join a rendered `<from> → <to>` transition string with the free-form
/// `details_human` detail.
///
/// Owner-approved composition (v0.8.1 patch, `render_summary`
/// no longer lets `transition` silently discard `details_human`):
/// `<transition>` alone when `detail` is empty, `<transition> —
/// <detail>` when both are present, and `detail` alone when there is no
/// transition at all (the pre-existing non-transition behaviour).
fn compose_details(transition: Option<String>, detail: &str) -> String {
    match transition {
        Some(t) if detail.is_empty() => t,
        Some(t) => format!("{t} — {detail}"),
        None => detail.to_owned(),
    }
}

/// Format a mutating-command success summary as a single line.
///
/// - [`OutputMode::Json`] → single-line compact [`OkEnvelope`] (UNCHANGED).
/// - [`OutputMode::Human`] → green gutter `▏ ` (via `Severity::Ok` accent)
///   followed by `<verb_object>: <details>`, where `<details>` COMPOSES
///   [`SummaryArgs::transition`] (coloured `<from> → <to>` via
///   [`paint_field`]) with `details_human` per [`compose_details`] —
///   the transition no longer replaces the detail string, it precedes
///   it. `details_human` is capped first when [`SummaryArgs::details_cap`]
///   is `Some` (canon-mandated ASCII `"..."` truncation, never the retired
///   `…`; see [`crate::ux::text::truncate_cell`]).
/// - [`OutputMode::Llm`] → terse plain `<verb_object>: <details>` (no
///   gutter, no colour). `<details>` composes the SAME transition,
///   rendered with [`ColorConfig::disabled`] so the endpoints stay
///   plain text, with `details_human` exactly as the human branch does
///   — UNCAPPED: `details_cap` is a human-terminal-legibility affordance
///   only (canon line 222), never applied here.
#[must_use]
pub fn render_summary(args: SummaryArgs<'_>) -> String {
    let SummaryArgs {
        command,
        topic,
        verb_object,
        details_human,
        details_json,
        mode,
        color,
        transition,
        details_cap,
    } = args;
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
            let transition_str =
                transition.map(|(from, to)| format!("{} → {}", paint_field(from, color), paint_field(to, color)));
            // Cap the human-only detail text BEFORE composing with the
            // transition, so a long revealed answer/prompt body cannot
            // blow up the summary line into an unreadable single line of
            // stray em-dashes (v0.8.1 patch). `details_cap` is `None` for
            // every caller except `answer`/`ask`'s mutation summary.
            let capped_details_human = match details_cap {
                Some(cap) => truncate_cell(details_human, cap),
                None => details_human.to_owned(),
            };
            let details = compose_details(transition_str, &capped_details_human);
            if details.is_empty() {
                format!("{gutter} {verb_object}")
            } else {
                format!("{gutter} {verb_object}: {details}")
            }
        }
        OutputMode::Llm => {
            // Terse plain — no gutter, no colour. LLM consumers parse
            // structured output; the gutter and ANSI escapes waste tokens.
            // The transition (when present) still renders here — via a
            // disabled ColorConfig so the endpoints stay plain text —
            // composed with details_human the same way the human branch
            // composes it. Skipping this would silently drop the
            // transition from every LLM-mode summary once the human
            // branch stops duplicating it into details_human.
            let plain = ColorConfig::disabled();
            let transition_str =
                transition.map(|(from, to)| format!("{} → {}", paint_field(from, &plain), paint_field(to, &plain)));
            let details = compose_details(transition_str, details_human);
            if details.is_empty() {
                verb_object.to_owned()
            } else {
                format!("{verb_object}: {details}")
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
