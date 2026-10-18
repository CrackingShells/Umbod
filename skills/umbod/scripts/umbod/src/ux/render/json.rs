//! JSON renderer — locked envelope schema wrapper for the `--json` output path.
//!
//! This module is the single entry point for all JSON output so sweep
//! leaves do not re-derive formatting decisions. The rules it enforces:
//!
//! 1. Mutating-command success envelopes → single compact line (no
//!    trailing newline inside the string; callers print via `println!`).
//! 2. Read-command payloads → pretty-printed multi-line JSON.
//! 3. No colour bytes anywhere in JSON output.
//!
//! Both helpers delegate to [`crate::ux::json`] for the actual
//! serialisation so the schema contract lives in one place.
//!
//! ## Usage
//!
//! ```text
//! // Mutating command success:
//! let line = JsonRenderer::envelope_line("init", Some("alpha"), json!({ "branch": "topic/alpha" }));
//! println!("{line}");
//!
//! // Read command payload (any Serialize value):
//! let pretty = JsonRenderer::read_pretty(&my_struct)?;
//! println!("{pretty}");
//! ```

use anyhow::{Context as _, Result};
use serde::Serialize;
use serde_json::Value;

use crate::ux::json::OkEnvelope;

/// Centralised JSON formatting for all three output kinds.
///
/// `JsonRenderer` has no state — every method is an associated function.
/// Constructing an instance is unnecessary; call the methods directly
/// as `JsonRenderer::envelope_line(...)` etc.
pub struct JsonRenderer;

impl JsonRenderer {
    /// Render a mutating-command success envelope as a single compact line.
    ///
    /// The returned string contains no newlines and no ANSI colour bytes.
    /// The caller should print it with `println!` (which adds the trailing
    /// newline) to produce the `{"ok":true,...}\n` shape expected by shell
    /// pipelines.
    ///
    /// `command` is the kebab-case subcommand name (e.g. `"init"`).
    /// `topic` is `None` for cross-topic commands (`validate`, `wake`
    /// dry-run, etc.). `details` is the per-command free-form payload.
    #[must_use]
    pub fn envelope_line(command: &str, topic: Option<&str>, details: Value) -> String {
        let env = match topic {
            // Topic-scoped command: include the topic slug in the envelope.
            Some(t) => OkEnvelope::new(command, t, details),
            // Cross-topic command (`validate`, `wake` dry-run, etc.): omit
            // the topic field so the envelope schema stays uniform.
            // EXPLICIT: `None` arm is load-bearing — cross-topic commands
            // must not carry a `topic` key in the JSON output.
            None => OkEnvelope::for_global(command, details),
        };
        env.to_line()
    }

    /// Render a read-command payload as pretty-printed JSON.
    ///
    /// The returned string has no colour bytes. It is multi-line (one key
    /// per line, 2-space indent). The caller should print it with
    /// `println!`.
    ///
    /// # Errors
    ///
    /// Returns an error if `value` cannot be serialised by
    /// [`serde_json::to_string_pretty`] (e.g. a non-string map key in a
    /// nested structure). In practice this is unreachable for the closed
    /// structs `umbod` serialises.
    #[must_use = "the caller must print or otherwise consume the rendered JSON string"]
    pub fn read_pretty<T: Serialize>(value: &T) -> Result<String> {
        serde_json::to_string_pretty(value)
            .context("failed to serialise read-command payload as pretty JSON")
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An envelope rendered via `envelope_line` must be a single line
    /// (no `\n`) and must contain no ANSI escape bytes (`\x1b`).
    #[test]
    fn envelope_line_is_single_line_and_colour_free() {
        let line =
            JsonRenderer::envelope_line("init", Some("alpha"), json!({ "branch": "topic/alpha" }));

        assert!(!line.contains('\n'), "envelope must not contain newlines");
        assert!(
            !line.contains('\x1b'),
            "envelope must not contain ANSI escapes"
        );
        // Verify basic structure: must have ok=true and command field.
        assert!(line.contains("\"ok\":true"), "envelope must have ok:true");
        assert!(
            line.contains("\"command\":\"init\""),
            "envelope must have command field"
        );
    }

    #[test]
    fn envelope_line_cross_topic_omits_topic_field() {
        let line = JsonRenderer::envelope_line("validate", None, json!({ "violations": 0 }));
        assert!(!line.contains("\"topic\""), "cross-topic envelope must not have topic field");
    }

    #[test]
    fn read_pretty_is_multiline_and_colour_free() {
        #[derive(Serialize)]
        struct Payload {
            count: u32,
            label: &'static str,
        }
        let payload = Payload {
            count: 3,
            label: "hello",
        };
        let pretty = JsonRenderer::read_pretty(&payload).expect("serialisation must succeed");

        assert!(
            pretty.contains('\n'),
            "pretty output must contain newlines"
        );
        assert!(
            !pretty.contains('\x1b'),
            "pretty output must not contain ANSI escapes"
        );
        assert!(
            pretty.contains("\"count\": 3"),
            "pretty output must contain the count field"
        );
    }
}
