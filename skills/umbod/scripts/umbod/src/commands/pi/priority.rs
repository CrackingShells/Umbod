//! `umbod priority <topic> <level>` — update STATUS priority field.
//!
//! Refuses on a `Closed` topic per the leaf spec — re-prioritising a
//! closed topic is meaningless and is treated as user error.
//!
//! Like the FSM commands, this handler runs inside the topic's worktree
//! so the priority-change commit lands on `topic/<slug>`. The
//! transition itself is *not* an FSM edge; STATUS is mutated directly
//! and committed with `chore(<slug>): priority <old> → <new>`.
//!
//! ## Hook bypass on the meta-commit
//!
//! Like [`crate::commands::pi::state_change`], the priority commit is
//! created via libgit2 (which does not run git hooks). See that
//! module's note for the rationale (test-flake avoidance in temp
//! repos that lack `umbod` on `PATH`).

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::cli::{OutputMode, PriorityLevel};
use crate::commits::CommitType;
use crate::git_ops::{commit_single_file_change, open_repo_on_working_branch};
use crate::identity::AuthorOverride;
use crate::state::{parse_status, write_status, Priority, TopicState};
use crate::topics::load_topic;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{from_to_value, render_summary, SummaryArgs};
use crate::ux::render::doc::Field;

/// Run the `umbod priority` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_priority_as`]
/// with `author = None` so existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_priority_as`].
#[allow(dead_code)]
pub fn run_priority(
    topic: &str,
    worktree_root: &Path,
    level: PriorityLevel,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_priority_as(topic, worktree_root, level, None, mode, color)
}

/// Run the `umbod priority <topic> <level>` command on the PI working
/// branch.
///
/// `worktree_root` is the project's working-tree root; `level` is the new
/// priority drawn from the CLI's [`PriorityLevel`] enum. `author`
/// overrides the resolved PI identity on the priority-change commit;
/// `None` falls back to `user.*` (or the synthetic `umbod` fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - STATUS is missing or fails to parse;
/// - the topic is in state `Closed` (priority is meaningless there);
/// - any libgit2 / I/O failure during STATUS write or commit.
pub fn run_priority_as(
    topic: &str,
    worktree_root: &Path,
    level: PriorityLevel,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    // Branch-alignment gate: PI lifecycle mutations land on `main`.
    open_repo_on_working_branch(worktree_root)?;
    let loaded = load_topic(worktree_root, topic).map_err(UmbodError::from)?;
    let status_path = loaded.status_path;
    // INTERLEAVE: `.map_err(UmbodError::from)` runs before the existing
    // `.with_context(...)` so the slug context is preserved without a
    // second "topic" mention (see the campaign Gotchas on the
    // NotFound-message regression pattern established in
    // `state_change.rs`).
    let (mut status, body) = parse_status(&status_path)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to read STATUS for topic `{topic}`"))?;

    if status.state == TopicState::Closed {
        return Err(UmbodError::Refused(format!(
            "refusing to set priority on closed topic `{topic}`; reopen first with `umbod reopen --confirm`"
        ))
        .into());
    }

    let new = priority_from_cli(level);
    let old = status.priority;
    if old == new {
        // EXPLICIT: no-op when the level is unchanged. Writing STATUS
        // and committing anyway would create a noise commit; refusing
        // would surprise scripts that re-set priority idempotently.
        // Print a no-op summary so callers see the unchanged state.
        print_priority_summary(topic, old, new, mode, color);
        return Ok(());
    }
    status.priority = new;

    write_status(&status_path, &status, &body)
        .with_context(|| format!("failed to write STATUS for topic `{topic}`"))?;

    commit_priority_change(worktree_root, topic, &status_path, old, new, author)?;
    print_priority_summary(topic, old, new, mode, color);
    Ok(())
}

/// Print the canonical priority-change success summary.
///
/// `details_human` is passed empty: [`render_summary`] derives
/// `<from> → <to>` itself from [`SummaryArgs::transition`] in both the
/// human and LLM branches (see that function's doc comment) — computing
/// the same string here would only duplicate it.
fn print_priority_summary(slug: &str, old: Priority, new: Priority, mode: OutputMode, color: &ColorConfig) {
    let from = priority_kebab(old);
    let to = priority_kebab(new);
    let verb_object = format!("priority topic {slug}");
    let details_json = from_to_value(from, to);
    // Typed transition lets the renderer colour the priority words
    // (human) or render them plain (LLM).
    let from_field = Field::Priority(old);
    let to_field = Field::Priority(new);
    println!(
        "{}",
        render_summary(SummaryArgs {
            command: "priority",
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

/// Translate the CLI's [`PriorityLevel`] into the library's [`Priority`].
///
/// The two enums are isomorphic but live in different modules (CLI vs
/// state schema). Keeping them separate lets the schema evolve
/// independently of the CLI surface; the cost is one tiny mapping
/// function in this module.
const fn priority_from_cli(level: PriorityLevel) -> Priority {
    match level {
        PriorityLevel::High => Priority::High,
        PriorityLevel::Normal => Priority::Normal,
        PriorityLevel::Low => Priority::Low,
    }
}

/// Stage the touched STATUS.md and commit on the current branch with
/// `chore(<slug>): priority <old> → <new>`.
///
/// Delegates staging, tree/commit construction and signature resolution
/// to the shared [`commit_single_file_change`] — this function now only
/// supplies the priority-change-specific summary text and the
/// diagnostic naming this command in particular, so a failure still
/// reads "failed to create priority-change commit" rather than the
/// helper's generic innermost frame.
fn commit_priority_change(
    worktree_root: &Path,
    slug: &str,
    status_path: &Path,
    old: Priority,
    new: Priority,
    author: Option<&AuthorOverride>,
) -> Result<()> {
    let summary = format!(
        "priority {} → {}",
        priority_kebab(old),
        priority_kebab(new)
    );
    commit_single_file_change(
        worktree_root,
        slug,
        status_path,
        CommitType::Chore,
        &summary,
        author,
    )
    .context("failed to create priority-change commit")
}

/// Kebab-case rendering of [`Priority`] for commit messages.
///
/// Matches the on-disk YAML spelling of the enum (driven by
/// `serde(rename_all = "kebab-case")`) so the commit message and the
/// STATUS frontmatter share a single vocabulary.
const fn priority_kebab(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}
