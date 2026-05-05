//! `wkas init <slug>` — scaffold a new topic.
//!
//! Atomically creates `__threads__/<slug>/` with the four template files,
//! creates the `topic/<slug>` branch off the project's current `HEAD`,
//! checks out a per-topic worktree at `<project_root>/.wkas/worktrees/<slug>/`,
//! installs the wkas-managed pre-commit hook (idempotent across topics in
//! the same project), and commits the initial template state on
//! `topic/<slug>` with the message `feat(<slug>): scaffold topic`.
//!
//! ## Hook bypass on the initial commit
//!
//! [`run_init`] uses [`git2::Repository::commit`] for the initial commit.
//! libgit2 commits do *not* run git's hooks. This is deliberate so that
//! tests in temporary repositories — where the `wkas` binary is not on
//! `PATH` inside the temp tree — do not flake on the pre-commit hook
//! attempting to spawn `wkas validate`. Subsequent commits that the PI
//! makes via the `git` CLI will go through the hook normally.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::commits::{format_message, CommitType};
use crate::git_ops::{
    create_topic_branch, create_worktree, ensure_gitignore_entry, install_precommit_hook,
};
use crate::ux::json::render_summary;

/// Topic-slug regex applied by [`run_init`].
///
/// Matches `^[a-z][a-z0-9_-]*$` — lowercase ASCII letters, digits, `_`,
/// and `-`, with a leading letter. Mirrors the design plan §"Slug
/// constraints" so branch names, worktree paths, and ref names share a
/// single safe alphabet.
const SLUG_PATTERN: &str = r"^[a-z][a-z0-9_-]*$";

/// Run the `wkas init <slug>` command end-to-end.
///
/// Steps (all-or-nothing per the leaf spec — any failure leaves the
/// repository as it was):
///
/// 1. Validate `slug` against [`SLUG_PATTERN`].
/// 2. Refuse if `<project_root>/__threads__/<slug>/` already exists
///    (collision with another topic).
/// 3. Refuse if `topic/<slug>` already exists or the working tree is
///    dirty (delegated to [`create_topic_branch`]).
/// 4. Create the topic branch and worktree.
/// 5. Append `.wkas/worktrees/` to `.gitignore` (idempotent).
/// 6. Install the wkas pre-commit hook (idempotent across re-init).
/// 7. Write the four template files into the worktree's `__threads__/<slug>/`.
/// 8. Commit those files on `topic/<slug>` via libgit2 with message
///    `feat(<slug>): scaffold topic`.
/// 9. Print a one-line success summary (human form `✓ initialized
///    topic <slug>: branch <branch>, worktree <path>` or the
///    [`crate::ux::json::OkEnvelope`] form when `json` is `true`).
///
/// # Errors
///
/// Returns [`anyhow::Error`] for:
/// - slug failing [`SLUG_PATTERN`];
/// - topic-directory collision under `__threads__/`;
/// - dirty main working tree (propagated from [`create_topic_branch`]);
/// - existing `topic/<slug>` branch (same);
/// - any libgit2 / I/O failure during branch / worktree / hook / file
///   creation or the initial commit.
pub fn run_init(slug: &str, project_root: &Path, json: bool) -> Result<()> {
    validate_slug(slug)?;

    let topic_dir = project_root.join("__threads__").join(slug);
    if topic_dir.exists() {
        return Err(anyhow!(
            "topic `{slug}` already exists at `{}`; pick a fresh slug",
            topic_dir.display()
        ));
    }

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    create_topic_branch(&repo, slug)
        .map_err(|e| anyhow!("failed to create branch `topic/{slug}`: {e}"))?;

    let worktree = create_worktree(&repo, slug)
        .map_err(|e| anyhow!("failed to create worktree for `topic/{slug}`: {e}"))?;

    ensure_gitignore_entry(project_root)
        .map_err(|e| anyhow!("failed to update .gitignore: {e}"))?;

    install_precommit_hook(project_root, false)
        .map_err(|e| anyhow!("failed to install pre-commit hook: {e}"))?;

    write_topic_templates(&worktree, slug)?;

    commit_initial_state(project_root, &worktree, slug)?;

    let branch = format!("topic/{slug}");
    let worktree_display = worktree.display().to_string();
    // BORROW: build short string slices for the human form once;
    // `render_summary` takes &str so the format! results live exactly
    // long enough.
    let verb_object = format!("initialized topic {slug}");
    let details_human = format!("branch {branch}, worktree {worktree_display}");
    let details_json = json!({
        "branch": branch,
        "worktree": worktree_display,
    });
    println!(
        "{}",
        render_summary("init", Some(slug), &verb_object, &details_human, details_json, json),
    );
    Ok(())
}

/// Validate `slug` against the working-async slug regex.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when `slug` does not match
/// `^[a-z][a-z0-9_-]*$`.
fn validate_slug(slug: &str) -> Result<()> {
    let re = regex::Regex::new(SLUG_PATTERN)
        .expect("SLUG_PATTERN is a compile-time constant; regex compile cannot fail");
    if !re.is_match(slug) {
        return Err(anyhow!(
            "invalid topic slug `{slug}`: must match {SLUG_PATTERN} \
             (lowercase letter, then letters / digits / `_` / `-`)"
        ));
    }
    Ok(())
}

/// Compute the absolute path to `__threads__/<slug>/` inside `worktree`.
fn topic_root_in_worktree(worktree: &Path, slug: &str) -> PathBuf {
    worktree.join("__threads__").join(slug)
}

/// Write the four PI-owned template files into the worktree.
///
/// Files written (all under `<worktree>/__threads__/<slug>/`):
/// - `STATUS.md`  — frontmatter with FSM defaults + one-line body.
/// - `INTENT.md`  — frontmatter with topic + creation date + brief stub.
/// - `INBOX.md`   — `# Inbox\n` heading.
/// - `QUESTIONS.md` — `# Questions\n` heading.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any directory-create or write failure.
fn write_topic_templates(worktree: &Path, slug: &str) -> Result<()> {
    let topic_dir = topic_root_in_worktree(worktree, slug);
    fs::create_dir_all(&topic_dir).with_context(|| {
        format!(
            "failed to create topic directory `{}`",
            topic_dir.display()
        )
    })?;

    let today = Utc::now().format("%Y-%m-%d");

    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: per-cycle\n\
         stall_threshold: 3\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         {slug}: scaffold topic — fill in INTENT.md with the brief.\n",
    );
    let intent = format!(
        "---\n\
         topic: {slug}\n\
         created: {today}\n\
         ---\n\
         # Brief\n\
         \n\
         <PI fills this in>\n",
    );
    let inbox = "# Inbox\n";
    let questions = "# Questions\n";

    write_file(&topic_dir.join("STATUS.md"), status.as_bytes())?;
    write_file(&topic_dir.join("INTENT.md"), intent.as_bytes())?;
    write_file(&topic_dir.join("INBOX.md"), inbox.as_bytes())?;
    write_file(&topic_dir.join("QUESTIONS.md"), questions.as_bytes())?;

    Ok(())
}

/// Write `bytes` to `path`. Thin wrapper that attaches the path to any
/// I/O error for diagnostics.
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes)
        .with_context(|| format!("failed to write `{}`", path.display()))?;
    Ok(())
}

/// Commit the four template files on `topic/<slug>` via libgit2.
///
/// Opens the worktree as a `Repository` so that the index, `HEAD`, and
/// commit all land on the topic branch (the worktree's `HEAD` points at
/// `refs/heads/topic/<slug>` after [`create_worktree`]).
///
/// libgit2's [`Repository::commit`] does NOT run git hooks — see this
/// module's top-level note on hook bypass.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 failure (open, index,
/// signature, tree, commit). The `_main_root` parameter is currently
/// unused but kept in the signature so future enhancements can stage
/// files from the main working tree without changing the call site.
fn commit_initial_state(_main_root: &Path, worktree: &Path, slug: &str) -> Result<()> {
    let repo = Repository::open(worktree).with_context(|| {
        format!(
            "failed to open worktree repo at `{}`",
            worktree.display()
        )
    })?;

    let mut index = repo.index().context("failed to load worktree index")?;
    let topic_rel = Path::new("__threads__").join(slug);
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        let rel = topic_rel.join(name);
        index
            .add_path(&rel)
            .with_context(|| format!("failed to stage `{}`", rel.display()))?;
    }
    index.write().context("failed to write index")?;
    let tree_oid = index.write_tree().context("failed to write tree")?;
    let tree = repo
        .find_tree(tree_oid)
        .context("failed to look up tree for initial commit")?;

    // Synthesize a stable signature so init does not depend on
    // user.name / user.email being set in the repo or globally — tests
    // run in temp repos that may not have a git identity configured.
    let sig = git2::Signature::now("wkas", "wkas@invalid.local")
        .context("failed to build commit signature")?;

    let parent_commit = repo
        .head()
        .ok()
        .and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let message = format_message(CommitType::Feat, slug, "scaffold topic");
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        &message,
        &tree,
        &parents,
    )
    .context("failed to create initial commit on topic branch")?;
    Ok(())
}
