//! `wkas ask <topic> "<question>"` — atomic append to a topic's
//! `QUESTIONS.md` with an auto-incremented Q-ID.
//!
//! Step 1 of the cmd-llm-signaling leaf. Atomically:
//!
//! 1. Resolves the topic via [`enumerate_topics`]; refuses on unknown slug.
//! 2. Looks up the latest cycle via [`latest_cycle`]. If a cycle exists
//!    on disk, the new question is stamped `*asked: cycle-N*`; otherwise
//!    the `asked:` line is omitted (pre-cycle ask, e.g. while the LLM is
//!    drafting the very first question for a brand-new topic).
//! 3. Delegates to [`append_question`], which mints the next `Q-NNN`,
//!    writes the section atomically (temp + rename), and returns the
//!    minted ID.
//! 4. Prints the minted ID + topic slug as either a single-line human
//!    summary or a `{ "q_id": ..., "topic": ... }` JSON object.
//!
//! Re-using [`append_question`] keeps the on-disk format and the
//! atomicity guarantee in one place: the writer is exercised by
//! `tests/questions_parser.rs` and now (transitively) by the cmd-ask
//! integration tests.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use serde::Serialize;

use crate::cycles::latest_cycle;
use crate::questions::append_question;
use crate::topics::{enumerate_topics, Topic};

/// JSON output schema for `wkas ask`.
///
/// Mirrors the leaf spec's `{ "q_id": "Q-NNN", "topic": "<slug>" }`
/// shape. Field order matches the declaration order; `serde_json`
/// emits keys in struct order.
#[derive(Debug, Clone, Serialize)]
pub struct AskOutput {
    /// The newly minted Q-ID (e.g. `Q-001`).
    pub q_id: String,
    /// The topic slug that received the question.
    pub topic: String,
}

/// Run the `wkas ask` command end-to-end.
///
/// `project_root` is the project / worktree root; tests bypass the
/// cwd resolver in [`crate::commands::llm::ask`] and pass an explicit
/// `tempfile::tempdir()` path here. `json` toggles the output shape:
/// `false` prints a single-line human summary; `true` prints a JSON
/// object with `q_id` and `topic` fields.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing or a sibling
///   `STATUS.md` is malformed);
/// - `topic` does not match any enumerated slug;
/// - reading `cycles/` to resolve `latest_cycle` fails (other than
///   `NotFound`, which is treated as "no cycles yet");
/// - [`append_question`] fails (parse error on a malformed
///   `QUESTIONS.md`, or any I/O error during the atomic write);
/// - JSON serialization fails when `json` is `true` (essentially
///   impossible for the closed schema).
pub fn run_ask(topic: &str, question_text: &str, project_root: &Path, json: bool) -> Result<()> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let resolved = find_topic(&topics, topic)?;

    // Pre-cycle ask is legitimate (the LLM may file an `errands`-shaped
    // question before begin-cycle ever runs); a missing `cycles/` dir
    // surfaces as `Ok(None)` from `latest_cycle`, which we map to
    // "omit the `asked:` line".
    let asked_cycle = latest_cycle(resolved)
        .with_context(|| format!("failed to read cycles for topic `{topic}`"))?;

    let new_id = append_question(&resolved.questions_path, question_text, asked_cycle)
        .with_context(|| format!("failed to append question to QUESTIONS.md for topic `{topic}`"))?;

    let output = AskOutput {
        q_id: new_id,
        topic: resolved.slug.clone(),
    };

    if json {
        let s = serde_json::to_string(&output).context("failed to serialize ask output as JSON")?;
        println!("{s}");
    } else {
        println!(
            "✓ ask: {q_id} appended to topic `{slug}`.",
            q_id = output.q_id,
            slug = output.topic,
        );
    }
    Ok(())
}

/// Locate the [`Topic`] matching `slug` in the enumerated list.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: returns a shared reference into the caller's Vec; no
    // ownership transfer.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}
