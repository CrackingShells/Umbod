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

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;

use crate::cli::OutputMode;
use crate::commits::{format_message, CommitType};
use crate::identity::AuthorOverride;
use crate::state::{can_transition, parse_status, write_status, StatusError, TopicState, Trigger};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{from_to_value, render_summary, SummaryArgs};
use crate::ux::render::doc::Field;

/// Apply `trigger` to the topic at `topic_root`'s STATUS, writing the
/// new state and committing on the current `HEAD` branch.
///
/// `topic_root` is the per-topic working directory — concretely
/// `<worktree>/__threads__/<slug>/`. Callers are expected to be running
/// inside the topic's worktree, where `topic/<slug>` is the active
/// branch (the design plan locks lifecycle commands to the worktree).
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
    let topic_root = worktree_root.join("__threads__").join(slug);
    let status_path = topic_root.join("STATUS.md");
    let (mut status, body) = parse_status(&status_path).map_err(|e| -> anyhow::Error {
        // A missing STATUS.md means the topic slug itself doesn't exist —
        // that's E_NOTFOUND, not an internal failure. Any other StatusError
        // (permission-denied I/O, malformed frontmatter, bad YAML) stays a
        // generic internal error: the topic exists but something else is
        // wrong, which isn't this helper's contract to diagnose.
        if let StatusError::Io { source, .. } = &e {
            if source.kind() == std::io::ErrorKind::NotFound {
                return UmbodError::NotFound(format!("topic `{slug}` not found (no STATUS.md at `{}`)", status_path.display())).into();
            }
        }
        anyhow::Error::new(e).context(format!("failed to read STATUS for topic `{slug}`"))
    })?;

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
    let repo = Repository::open(worktree_root).with_context(|| {
        format!(
            "failed to open worktree repo at `{}`",
            worktree_root.display()
        )
    })?;

    // Compute the path relative to the worktree root for `index.add_path`.
    let rel = status_path
        .strip_prefix(worktree_root)
        .map_err(|_| anyhow!(
            "STATUS path `{}` is not under worktree root `{}`",
            status_path.display(),
            worktree_root.display()
        ))?;

    let mut index = repo.index().context("failed to load worktree index")?;
    index
        .add_path(rel)
        .with_context(|| format!("failed to stage `{}`", rel.display()))?;
    index.write().context("failed to write index")?;
    let tree_oid = index.write_tree().context("failed to write tree")?;
    let tree = repo.find_tree(tree_oid).context("failed to look up tree")?;

    let sig = crate::identity::pi_signature(&repo, author)?;

    let parent_commit = repo
        .head()
        .ok()
        .and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let summary = format!("state change {from} → {to}");
    let message = format_message(CommitType::Chore, slug, &summary);
    repo.commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create state-change commit")?;
    Ok(())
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
