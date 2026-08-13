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

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;

use crate::cli::{OutputMode, PriorityLevel};
use crate::commits::{format_message, CommitType};
use crate::git_ops::assert_head_on_working_branch;
use crate::identity::AuthorOverride;
use crate::state::{parse_status, write_status, Priority, TopicState};
use crate::ux::color::ColorConfig;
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

/// Run the `umbod priority <topic> <level>` command inside the topic's
/// worktree.
///
/// `worktree_root` is the per-topic worktree path; `level` is the new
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
    let repo = Repository::open(worktree_root)
        .with_context(|| format!("failed to open git repo at `{}`", worktree_root.display()))?;
    assert_head_on_working_branch(&repo)?;
    let topic_root = worktree_root.join("__threads__").join(topic);
    let status_path = topic_root.join("STATUS.md");
    let (mut status, body) = parse_status(&status_path)
        .with_context(|| format!("failed to read STATUS for topic `{topic}`"))?;

    if status.state == TopicState::Closed {
        return Err(anyhow!(
            "refusing to set priority on closed topic `{topic}`; reopen first with `umbod reopen --confirm`"
        ));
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
fn commit_priority_change(
    worktree_root: &Path,
    slug: &str,
    status_path: &Path,
    old: Priority,
    new: Priority,
    author: Option<&AuthorOverride>,
) -> Result<()> {
    let repo = Repository::open(worktree_root).with_context(|| {
        format!(
            "failed to open worktree repo at `{}`",
            worktree_root.display()
        )
    })?;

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

    let summary = format!(
        "priority {} → {}",
        priority_kebab(old),
        priority_kebab(new)
    );
    let message = format_message(CommitType::Chore, slug, &summary);
    repo.commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create priority-change commit")?;
    Ok(())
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
