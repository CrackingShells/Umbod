//! `umbod ask <topic> "<question>" [--hard]` — atomic append to a
//! topic's `QUESTIONS.md` with an auto-incremented Q-ID.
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
//!    minted ID. The per-question priority is recorded as
//!    `*priority: soft*` (default) or `*priority: hard*` (when `--hard`
//!    was passed).
//! 4. Prints the minted ID + topic slug + priority as either a
//!    single-line human summary or a
//!    `{ "q_id": ..., "topic": ..., "priority": "soft"|"hard" }` JSON
//!    object.
//!
//! Re-using [`append_question`] keeps the on-disk format and the
//! atomicity guarantee in one place: the writer is exercised by
//! `tests/questions_parser.rs` and now (transitively) by the cmd-ask
//! integration tests.
//!
//! # Soft vs hard semantics
//!
//! Soft `umbod ask` records a steering question without halting the
//! cycle: the topic stays `active`, the agent keeps producing the work
//! it can do without the answer, and the open question surfaces in
//! `umbod questions` so the PI sees it. Hard `umbod ask`
//! preserves the legacy "cycle cannot proceed" semantic: the topic is
//! excluded from `umbod next` selection (derived `blocked`) until the
//! PI fills the `*answer:*` block.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::latest_cycle;
use crate::questions::{append_question, QuestionPriority};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::json::{render_summary, SummaryArgs};

/// JSON output schema for `umbod ask`.
///
/// Mirrors the leaf spec's `{ "q_id": "Q-NNN", "topic": "<slug>",
/// "priority": "soft"|"hard" }` shape. Field order matches the
/// declaration order; `serde_json` emits keys in struct order.
#[derive(Debug, Clone, Serialize)]
pub struct AskOutput {
    /// The newly minted Q-ID (e.g. `Q-001`).
    pub q_id: String,
    /// The topic slug that received the question.
    pub topic: String,
    /// Priority recorded for this question — `"soft"` or `"hard"`. The
    /// agent uses this to confirm what was actually written to disk.
    pub priority: &'static str,
}

/// Run the `umbod ask` command end-to-end.
///
/// `project_root` is the project / worktree root; tests bypass the
/// cwd resolver in [`crate::commands::llm`] and pass an explicit
/// `tempfile::tempdir()` path here. `hard` mirrors the clap flag:
/// `false` (default) records the question as soft (cycle keeps
/// running); `true` records it as hard so the topic is excluded from
/// selection as (derived) `blocked` until answered. `json` toggles the
/// output shape: `false`
/// prints a single-line human summary; `true` prints a JSON object
/// with `q_id`, `topic`, and `priority` fields.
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
pub fn run_ask(
    topic: &str,
    question_text: &str,
    hard: bool,
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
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

    // EXPLICIT: the soft default is the new behaviour from R01-amendment
    // "umbod-ask softening"; `--hard` opts back into the legacy blocking
    // semantic for genuinely cycle-blocking questions.
    let priority = if hard {
        QuestionPriority::Hard
    } else {
        QuestionPriority::Soft
    };

    let new_id = append_question(&resolved.questions_path, question_text, asked_cycle, priority)
        .with_context(|| format!("failed to append question to QUESTIONS.md for topic `{topic}`"))?;

    let output = AskOutput {
        q_id: new_id,
        topic: resolved.slug.clone(),
        priority: priority.label(),
    };

    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string(&output).context("failed to serialize ask output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("ask topic {slug}", slug = output.topic);
        let details_human = format!("{q_id} ({prio}) appended", q_id = output.q_id, prio = output.priority);
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "ask",
                topic: Some(&output.topic),
                verb_object: &verb_object,
                details_human: &details_human,
                details_json: serde_json::Value::Null,
                mode,
                color,
                transition: None,
            }),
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
