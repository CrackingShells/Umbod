//! `wkas init <slug>` — scaffold a new topic.
//!
//! **Status (amendment A1, transitional).** This module is currently a
//! validation-only stub: it checks the slug, opens the repo, and creates
//! `topic/<slug>` off `HEAD`, then bails. The post-A1 semantics
//! (committing the four PI files into `<project_root>/__threads__/<slug>/`
//! on `main` before branching) are landed by sibling leaf
//! `init_commits_on_main`. This stub keeps the workspace compilable and
//! preserves slug-validation tests until that leaf lands.
//!
//! ## Hook bypass on the initial commit (post-A1)
//!
//! Once the post-A1 leaf rewires this command to commit on `main` via
//! libgit2, hook bypass keeps mattering: libgit2 commits do *not* run
//! git's hooks. This is deliberate so that tests in temporary
//! repositories — where the `wkas` binary is not on `PATH` inside the
//! temp tree — do not flake on the pre-commit hook attempting to spawn
//! `wkas validate`. Subsequent commits that the PI makes via the `git`
//! CLI will go through the hook normally.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;

use crate::commits::{format_message, CommitType};
use crate::git_ops::create_topic_branch;

/// Topic-slug regex applied by [`run_init`].
///
/// Matches `^[a-z][a-z0-9_-]*$` — lowercase ASCII letters, digits, `_`,
/// and `-`, with a leading letter. Mirrors the design plan §"Slug
/// constraints" so branch names, worktree paths, and ref names share a
/// single safe alphabet.
const SLUG_PATTERN: &str = r"^[a-z][a-z0-9_-]*$";

/// Run the `wkas init <slug>` command end-to-end.
///
/// **Transitional behaviour (amendment A1).** Validates the slug,
/// rejects topic-directory collisions, opens the repo, creates the
/// `topic/<slug>` branch, then bails with a transitional error. The
/// post-A1 semantics (PI files committed on `main`, no worktree side
/// effect, pre-commit hook installed) are landed by sibling leaf
/// `init_commits_on_main`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for:
/// - slug failing [`SLUG_PATTERN`];
/// - topic-directory collision under `__threads__/`;
/// - dirty main working tree (propagated from [`create_topic_branch`]);
/// - existing `topic/<slug>` branch (same);
/// - the transitional bail surfaced after `create_topic_branch`
///   succeeds (until sibling leaf `init_commits_on_main` lands).
pub fn run_init(slug: &str, project_root: &Path, json: bool) -> Result<()> {
    // Keep slug validation as the first step so existing slug-validation
    // tests still pass before we bail.
    validate_slug(slug)?;

    let topic_dir = project_root.join("__threads__").join(slug);
    if topic_dir.exists() {
        return Err(anyhow!(
            "topic `{slug}` already exists at `{}`; pick a fresh slug",
            topic_dir.display()
        ));
    }

    // TODO(A1): replaced by sibling leaf `init_commits_on_main` —
    // post-A1 semantics open the repo, scaffold the four PI files into
    // `<project_root>/__threads__/<slug>/` on `main`, commit them,
    // create `topic/<slug>` from main HEAD, install the pre-commit
    // hook, and never touch a worktree. The bail below keeps the
    // workspace compiling without leaving any half-created state on
    // disk; the slug-validation and topic-collision checks above are
    // preserved so callers still see those errors first.
    let _ = (project_root, json);
    // Keep the `create_topic_branch` import live until the P2 leaf
    // wires it back into the post-A1 init flow.
    let _keep: fn(&Repository, &str) -> _ = create_topic_branch;
    Err(anyhow!(
        "wkas init is being rewritten in amendment A1 (init_commits_on_main); \
         use the sibling leaf's binary for now"
    ))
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
// TODO(A1): rewired (and likely renamed to `topic_root_in_main`) by
// sibling leaf `init_commits_on_main`; kept here under `dead_code` so
// the private helper can be lifted with minimal diff churn when that
// leaf lands.
#[allow(dead_code)]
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
// TODO(A1): reused (with adapted target path) by sibling leaf
// `init_commits_on_main`; kept under `dead_code` until then.
#[allow(dead_code)]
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
// TODO(A1): reused by sibling leaf `init_commits_on_main`; kept under
// `dead_code` until then.
#[allow(dead_code)]
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes)
        .with_context(|| format!("failed to write `{}`", path.display()))?;
    Ok(())
}

// TODO(A1): rewired by sibling leaf `init_commits_on_main` to commit
// on `main` (not `topic/<slug>`) before branching off. Kept here under
// `dead_code` so the libgit2 plumbing can be lifted with minimal diff
// churn when that leaf lands.
#[allow(dead_code)]
/// Commit the four template files on `topic/<slug>` via libgit2.
///
/// Opens the worktree as a `Repository` so that the index, `HEAD`, and
/// commit all land on the topic branch (the worktree's `HEAD` points at
/// `refs/heads/topic/<slug>` after the runtime checks it out).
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
