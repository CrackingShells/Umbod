//! Shared helper for the `pause`, `resume`, `reopen`, `close` handlers.
//!
//! Each PI state-change command boils down to the same three steps:
//! load STATUS, run [`crate::state::can_transition`], write STATUS and
//! commit on the topic branch with `chore(<slug>): state change <from>
//! → <to>`. This module factors that path so the per-command modules
//! stay focused on their FSM trigger and any pre-flight gating
//! (e.g. `--confirm` for `reopen`).
//!
//! ## Hook bypass on the meta-commit
//!
//! The state-change commit is created via libgit2's
//! [`git2::Repository::commit`], which does not run git hooks. The
//! pre-commit hook would pass on a STATUS-only edit (the schema is
//! intact), but bypassing it keeps tests in temp repos from flaking
//! when the `umbod` binary is not on `PATH` inside the temp tree.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::cli::OutputMode;
use crate::commits::CommitType;
use crate::git_ops::commit_single_file_change;
use crate::identity::AuthorOverride;
use crate::state::{can_transition, parse_status, write_status, TopicState, Trigger};
use crate::topics::load_topic;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{from_to_value, render_summary, SummaryArgs};
use crate::ux::render::doc::Field;

/// Apply `trigger` to the topic at `topic_root`'s STATUS, writing the
/// new state and committing on the current `HEAD` branch.
///
/// `topic_root` is the per-topic working directory — concretely
/// `<project>/__threads__/<slug>/`. Callers run on the PI working branch
/// (gated by `open_repo_on_working_branch`); the commit touches only
/// STATUS.md, never other staged content.
///
/// The repository for the commit is opened at `worktree_root` rather
/// than `topic_root` so libgit2 finds the worktree's `HEAD` (one level
/// above `__threads__/`).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `STATUS.md` is missing or fails to parse;
/// - the FSM rejects `(state, trigger)` ([`can_transition`] returns
///   [`crate::state::TransitionError::Illegal`]);
/// - any libgit2 / I/O failure during STATUS write or commit.
pub fn apply_state_change(
    worktree_root: &Path,
    slug: &str,
    trigger: Trigger,
    author: Option<&AuthorOverride>,
) -> Result<(TopicState, TopicState)> {
    let loaded = load_topic(worktree_root, slug).map_err(UmbodError::from)?;
    let status_path = loaded.status_path;
    // The exhaustive `From<StatusError> for UmbodError` (see
    // `src/ux/error.rs`) now covers strictly more than the hand-inlined
    // match this replaced: a missing STATUS.md still maps to
    // `UmbodError::NotFound`, and malformed frontmatter — previously
    // left on the generic `E_INTERNAL` fallback — now maps to
    // `UmbodError::SchemaInvalid` (`E_SCHEMA`, exit 2).
    //
    // The one thing the generic `From` impl cannot reproduce is the
    // slug: `f690266`'s hand-inlined `NotFound` message built the slug
    // INTO the error body (`"topic \`{slug}\` not found ..."`), but a
    // `From` impl only ever sees the bare `StatusError` and has no way
    // to know which topic asked for it. The `.context(...)` layer below
    // recovers the slug without restating "topic" (the root message
    // already says "topic not found: ..."), so `main.rs`'s `{err:#}`
    // rendering reads as ``\`{slug}\`: topic not found: ...`` rather
    // than stuttering. `main.rs:154` walks the whole chain via
    // `err.chain().find_map(...)`, so the `.context(...)` layer does not
    // hide the `UmbodError` from that lookup — see the campaign Gotchas.
    let (mut status, body) = parse_status(&status_path)
        .map_err(UmbodError::from)
        .context(format!("`{slug}`"))?;

    let from = status.state;
    let to = can_transition(from, trigger).map_err(|e| {
        UmbodError::Refused(format!(
            "refusing to apply `{trigger:?}` to topic `{slug}` (state {from}): {e}"
        ))
    })?;
    status.state = to;
    write_status(&status_path, &status, &body)
        .with_context(|| format!("failed to write STATUS for topic `{slug}`"))?;

    commit_state_change(worktree_root, slug, &status_path, from, to, author)?;
    Ok((from, to))
}

/// Stage the touched `STATUS.md` and commit on the current branch with
/// the canonical state-change message.
///
/// Delegates staging, tree/commit construction and signature resolution
/// to the shared [`commit_single_file_change`] — this function now only
/// supplies the state-change-specific summary text and the
/// diagnostic naming this command in particular, so a failure still
/// reads "failed to create state-change commit" rather than the
/// helper's generic innermost frame.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 / index failure.
fn commit_state_change(
    worktree_root: &Path,
    slug: &str,
    status_path: &Path,
    from: TopicState,
    to: TopicState,
    author: Option<&AuthorOverride>,
) -> Result<()> {
    let summary = format!("state change {from} → {to}");
    commit_single_file_change(
        worktree_root,
        slug,
        status_path,
        CommitType::Chore,
        &summary,
        author,
    )
    .context("failed to create state-change commit")
}

/// Print the canonical one-line success summary for a state-change
/// command (`pause`, `resume`, `reopen`, `close`).
///
/// `command` is the kebab-case verb (`"pause"` etc.), `slug` is the
/// topic, and `from` / `to` are the FSM endpoints. Emits either the
/// [`crate::ux::json::OkEnvelope`] form (JSON mode) or the green-gutter
/// human form `▏ <verb> topic <slug>: <from> → <to>` (human mode)
/// or the terse plain form (LLM mode), routed through
/// [`render_summary`].
///
/// `details_human` is passed empty: [`render_summary`] renders the
/// `<from> → <to>` pair itself from [`SummaryArgs::transition`] in both
/// the human and LLM branches, so recomputing the same string here
/// would just be a duplicate that `render_summary` used to discard
/// silently (a state-change/priority commit message still spells out
/// `<from> → <to>` in prose — see [`commit_state_change`] — this
/// summary line is a separate, user-facing rendering of the same data).
pub fn print_state_change_summary(
    command: &str,
    slug: &str,
    from: TopicState,
    to: TopicState,
    mode: OutputMode,
    color: &ColorConfig,
) {
    let verb = match command {
        "pause" => "paused",
        "resume" => "resumed",
        "reopen" => "reopened",
        "close" => "closed",
        // EXPLICIT: every state-change handler routes through one of
        // the four verbs above. A new variant would need a new arm.
        other => other,
    };
    let from_s = from.to_string();
    let to_s = to.to_string();
    let verb_object = format!("{verb} topic {slug}");
    let details_json = from_to_value(&from_s, &to_s);
    // Typed transition lets the renderer colour the state words (human)
    // or render them plain (LLM) — see render_summary's doc comment.
    let from_field = Field::State(from);
    let to_field = Field::State(to);
    println!(
        "{}",
        render_summary(SummaryArgs {
            command,
            topic: Some(slug),
            verb_object: &verb_object,
            details_human: "",
            details_json,
            mode,
            color,
            transition: Some((&from_field, &to_field)),
            details_cap: None,
        }),
    );
}
