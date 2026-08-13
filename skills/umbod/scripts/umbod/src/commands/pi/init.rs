//! `umbod init <slug>` — scaffold a new topic on the configured working branch (default `main`).
//!
//! Post-amendment-A1 semantics. `umbod init` performs every protocol
//! action against the project's main checkout in a single pass:
//!
//! 1. Validates the slug and refuses on `__threads__/<slug>/` collision.
//! 2. Refuses if the main working tree has uncommitted tracked changes.
//! 3. Installs the pre-commit hook (idempotent across topics).
//! 4. Ensures `<project_root>/.gitignore` carries the umbod-managed
//!    `.umbod/` rule (idempotent across topics) so machine-local
//!    runtime state under `<topic_root>/.umbod/` (ack marker, stall
//!    counter, `cycle.lock`) does not surface as untracked clutter
//!    in `git status` after PI ack.
//! 5. Writes the four PI-owned templates
//!    (`STATUS.md` / `INTENT.md` / `INBOX.md` / `QUESTIONS.md`) under
//!    `<project_root>/__threads__/<slug>/`.
//! 6. Commits the four paths (plus `.gitignore` when step 4 modified
//!    it) on `main` via libgit2 with message
//!    `feat(<slug>): scaffold topic`.
//! 7. Creates `topic/<slug>` from the just-created scaffold commit.
//!
//! Worktree creation is deliberately **not** a `umbod` concern. The
//! LLM runtime owns the worktree where it spawns the cycle agent, so
//! this command never touches `.umbod/worktrees/`. The `.gitignore`
//! mutation is limited to the umbod-managed sentinel block (see
//! [`crate::gitignore`]); user-authored rules are preserved verbatim.
//!
//! ## Selective staging
//!
//! Step 5 stages only the four scaffolded files via a scratch
//! `git2::Index` seeded from `HEAD`'s tree (see sibling
//! `commands::pi::ack`). Any unrelated work the PI may have already
//! `git add`-ed in their on-disk index is left untouched and does not
//! leak into the scaffold commit.
//!
//! ## Hook bypass on the scaffold commit
//!
//! The scaffold commit goes through libgit2 directly, which does NOT
//! run git hooks. This is deliberate so that tests in temporary
//! repositories — where the `umbod` binary is not on `PATH` inside the
//! temp tree — do not flake on the pre-commit hook attempting to spawn
//! `umbod validate`. Subsequent commits the PI makes via the `git` CLI
//! go through the hook normally.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::cli::OutputMode;
use crate::commits::CommitType;
use crate::git_ops::{assert_head_on_working_branch, install_precommit_hook, HookInstallResult};
use crate::gitignore::ensure_gitignore_entries;
use crate::identity::AuthorOverride;
use crate::ux::color::ColorConfig;
use crate::ux::json::{render_summary, SummaryArgs};

/// The umbod-managed `.gitignore` entries. Currently a single rule:
/// `.umbod/`, which gitignores the runtime-state directory each topic
/// root grows after `umbod ack` / cycle work (`ack` marker, stall
/// `counter`, `cycle.lock`).
const GITIGNORE_UMBOD_ENTRIES: &[&str] = &[".umbod/"];

/// Topic-slug regex applied by [`run_init`].
///
/// Matches `^[a-z][a-z0-9_-]*$` — lowercase ASCII letters, digits, `_`,
/// and `-`, with a leading letter. Mirrors the design plan §"Slug
/// constraints" so branch names, worktree paths, and ref names share a
/// single safe alphabet.
const SLUG_PATTERN: &str = r"^[a-z][a-z0-9_-]*$";

/// The four PI-owned mailbox files scaffolded under
/// `__threads__/<slug>/`. Order matches the canonical
/// STATUS / INTENT / INBOX / QUESTIONS reading order used everywhere
/// else in the codebase.
const PI_FILE_NAMES: [&str; 4] = ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"];

/// Run the `umbod init <slug>` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_init_as`] with
/// `author = None` so the 67 existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_init_as`].
#[allow(dead_code)]
pub fn run_init(slug: &str, project_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_init_as(slug, project_root, None, mode, color)
}

/// Run the `umbod init <slug>` command end-to-end.
///
/// Validates the slug, refuses on collision or dirty main, installs
/// the pre-commit hook, scaffolds the four PI files under
/// `<project_root>/__threads__/<slug>/`, commits them on `main` via
/// libgit2, and finally creates `topic/<slug>` from the just-created
/// scaffold commit. See the module-level doc for the full flow.
///
/// `author` overrides the resolved PI identity on the scaffold commit;
/// `None` falls back to `user.*` (or the synthetic `umbod` fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] for:
/// - slug failing [`SLUG_PATTERN`];
/// - topic-directory collision under `__threads__/`;
/// - opening the project repository (no `.git/`, corrupt repo);
/// - [`UmbodError::Refused`](crate::ux::error::UmbodError::Refused) when HEAD is not on the
///   configured working branch (default `main`, overridable via `umbod.pi.branch`);
/// - dirty main working tree (uncommitted tracked changes);
/// - hook installation conflict — surfaces
///   [`HookInstallResult::ConflictRequiresForce`] as an error so the
///   PI is not silently left without a hook;
/// - any I/O failure while ensuring the umbod-managed `.gitignore`
///   block (read, atomic write, rename) — see
///   [`crate::gitignore::ensure_gitignore_entries`];
/// - any I/O failure while writing the four template files;
/// - existing `topic/<slug>` branch (refused before any filesystem
///   side effect so a re-run on a half-failed init does not silently
///   stomp prior work);
/// - any libgit2 failure during selective staging or the scaffold
///   commit (blob, index, signature, tree, commit);
/// - the post-commit `topic/<slug>` branch creation (libgit2 ref
///   write).
pub fn run_init_as(
    slug: &str,
    project_root: &Path,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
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
            "failed to open project repository at `{}`",
            project_root.display()
        )
    })?;

    assert_head_on_working_branch(&repo)?;
    refuse_on_dirty_main(&repo)?;

    // Refuse on existing `topic/<slug>` BEFORE any filesystem write
    // so a re-run on a half-failed init never silently stomps prior
    // work. The actual `repo.branch(...)` call lower down would also
    // refuse, but doing the probe here keeps the failure mode
    // pre-side-effect.
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_ok()
    {
        return Err(anyhow!(
            "branch `{branch_name}` already exists; refusing to overwrite"
        ));
    }

    // Install the hook BEFORE the scaffold commit so re-runs of init
    // (after a failure mid-way) do not leave a project with files but
    // no hook. Hook install is idempotent via the `# umbod-managed`
    // sentinel; passing `force=false` means a foreign hook surfaces as
    // ConflictRequiresForce, which we propagate as an error.
    let hook_status = install_precommit_hook(project_root, false)
        .context("failed to install pre-commit hook")?;
    let hook_label = hook_status_label(hook_status);
    if matches!(hook_status, HookInstallResult::ConflictRequiresForce) {
        return Err(anyhow!(
            "refusing to overwrite existing `.git/hooks/pre-commit` (no `# umbod-managed` \
             sentinel); back it up or remove it before re-running `umbod init {slug}`"
        ));
    }

    let gitignore_modified = ensure_gitignore_entries(project_root, GITIGNORE_UMBOD_ENTRIES)
        .with_context(|| {
            format!(
                "failed to ensure umbod-managed `.gitignore` entries at `{}`",
                project_root.display()
            )
        })?;

    write_topic_templates(&topic_dir, slug)?;

    let commit_oid = commit_scaffold_on_main(&repo, slug, gitignore_modified, author)?;

    // Create the branch directly from the scaffold commit OID. We
    // bypass `git_ops::create_topic_branch` here because that helper
    // re-runs a dirty-tree check via `repo.statuses`, which would
    // surface the four just-committed files as "tracked changes" — the
    // on-disk index has not been refreshed against the new HEAD tree
    // (we deliberately committed via a scratch index to preserve the
    // user's on-disk index intact). The branch-existence guard already
    // ran above, so the only remaining failure mode is a libgit2 write
    // error on the ref itself.
    let scaffold_commit = repo
        .find_commit(commit_oid)
        .context("failed to look up scaffold commit by oid")?;
    repo.branch(&branch_name, &scaffold_commit, false)
        .with_context(|| format!("failed to create branch `{branch_name}`"))?;

    let intent_rel = format!("__threads__/{slug}/INTENT.md");
    let details_human = format!("branch {branch_name}, INTENT.md at {intent_rel}");
    let details_json = json!({
        "branch": branch_name,
        "main_commit": commit_oid.to_string(),
        "intent_path": intent_rel,
        "hook_status": hook_label,
        "gitignore_modified": gitignore_modified,
    });
    let verb_object = format!("initialized topic {slug}");
    println!(
        "{}",
        render_summary(SummaryArgs {
            command: "init",
            topic: Some(slug),
            verb_object: &verb_object,
            details_human: &details_human,
            details_json,
            mode,
            color,
            transition: None,
            details_cap: None,
        }),
    );
    Ok(())
}

/// Validate `slug` against the umbod slug regex.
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

/// Refuse if `repo`'s working tree has uncommitted tracked changes.
///
/// Mirrors [`crate::git_ops::create_topic_branch`]'s dirty-tree check
/// but applies it before scaffolding so we never write template files
/// into a tree the PI has not committed. Untracked files are ignored
/// — `umbod init` itself is about to create new files, and unrelated
/// scratch files in the project root are not the PI's responsibility
/// to commit before running this command.
fn refuse_on_dirty_main(repo: &Repository) -> Result<()> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = repo
        .statuses(Some(&mut opts))
        .context("failed to read git status on main")?;
    if !statuses.is_empty() {
        return Err(anyhow!(
            "working tree has uncommitted tracked changes; commit or stash before \
             running `umbod init`"
        ));
    }
    Ok(())
}

/// Map a [`HookInstallResult`] to the JSON-serialised label used in
/// `umbod init --json` output.
const fn hook_status_label(status: HookInstallResult) -> &'static str {
    match status {
        HookInstallResult::Installed => "installed",
        HookInstallResult::Already => "already_present",
        HookInstallResult::ConflictRequiresForce => "conflict_requires_force",
        // EXPLICIT: `Overwritten` is currently unreachable because
        // `run_init` always passes `force=false` to
        // `install_precommit_hook`. The label is kept so future use of
        // `force=true` (e.g. a `umbod init --force` flag) does not need
        // to round-trip back through this match.
        HookInstallResult::Overwritten => "overwritten",
    }
}

/// Write the four PI-owned template files into `topic_dir`.
///
/// Files written (all under `topic_dir`):
/// - `STATUS.md`  — frontmatter with FSM defaults + one-line body.
/// - `INTENT.md`  — frontmatter with topic + creation date + brief stub.
/// - `INBOX.md`   — `# Inbox\n` heading.
/// - `QUESTIONS.md` — `# Questions\n` heading.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any directory-create or write failure.
fn write_topic_templates(topic_dir: &Path, slug: &str) -> Result<()> {
    fs::create_dir_all(topic_dir).with_context(|| {
        format!(
            "failed to create topic directory `{}`",
            topic_dir.display()
        )
    })?;

    let today = Utc::now().format("%Y-%m-%d");

    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: needs-pi-review\n\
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

/// Selectively stage and commit the scaffolded PI files (and
/// optionally `.gitignore`) on the current branch — which `run_init`
/// calls while `HEAD` points at `main`. Returns the new commit's
/// `Oid`.
///
/// Delegates to [`crate::git_ops::commit_scoped`], the shared
/// scoped-commit primitive: it builds the commit tree from a scratch
/// `git2::Index` seeded from `HEAD`'s tree (when one exists) and
/// overlays only the paths named here, then refreshes the on-disk
/// index for exactly those paths so a subsequent `repo.statuses` call
/// in this process (e.g. a re-run of `umbod init` for a sibling topic)
/// does not see the just-committed files as dirty. Any unrelated
/// content already staged in the user's on-disk index cannot leak
/// into the scaffold commit's tree, because `commit_scoped` never
/// seeds from `repo.index()`.
///
/// The `.gitignore` overlay is decided HERE, not inside
/// `commit_scoped`: the primitive knows nothing about `.gitignore`
/// semantics, so the caller (this function) only includes that path
/// in the list when `include_gitignore` is true — i.e. when
/// `ensure_gitignore_entries` actually modified the file. Appending
/// it unconditionally would stage a no-op path on every sibling-topic
/// `init`.
///
/// libgit2's [`Repository::commit`] does NOT run git hooks — see the
/// module-level note on hook bypass.
fn commit_scaffold_on_main(
    repo: &Repository,
    slug: &str,
    include_gitignore: bool,
    author: Option<&AuthorOverride>,
) -> Result<git2::Oid> {
    // The four PI-file paths, relative to the project root, plus
    // `.gitignore` only when it was actually modified.
    let topic_rel = Path::new("__threads__").join(slug);
    let mut paths: Vec<PathBuf> = PI_FILE_NAMES.iter().map(|name| topic_rel.join(name)).collect();
    if include_gitignore {
        paths.push(PathBuf::from(".gitignore"));
    }

    // Attribute the scaffold commit to the PI's git identity (`user.*`),
    // falling back to the synthetic `umbod` identity when unset so init
    // never fails in a repo without a configured git identity.
    let sig = crate::identity::pi_signature(repo, author)?;

    // `commit_scoped` handles the empty-repo case (no `HEAD` yet)
    // itself — the scratch index simply starts empty and the overlaid
    // paths become the commit's entire tree — so we hand it the
    // parent resolution unchanged rather than pre-checking here.
    let oid = crate::git_ops::commit_scoped(repo, &paths, &sig, CommitType::Feat, slug, "scaffold topic")
        .context("failed to create scaffold commit on main")?;

    // `paths` always contains at least the four PI files, so
    // `commit_scoped` cannot return `Ok(None)` (its empty-paths
    // no-op path) here. Belt-and-braces surface, not a real branch.
    oid.ok_or_else(|| anyhow!("commit_scoped unexpectedly made no commit for a non-empty path list"))
}
