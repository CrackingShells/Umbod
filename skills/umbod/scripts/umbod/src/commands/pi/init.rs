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
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::cli::OutputMode;
use crate::commits::{format_message, CommitType};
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

/// Stage one workdir-relative path into a scratch [`git2::Index`] by
/// reading the file from disk, writing a blob, and pushing a manual
/// [`git2::IndexEntry`]. Used by [`commit_scaffold_on_main`] for both
/// the four PI files and `.gitignore` (when modified).
fn stage_workdir_path(
    repo: &Repository,
    scratch: &mut git2::Index,
    workdir: &Path,
    rel: &Path,
) -> Result<()> {
    let abs = workdir.join(rel);
    let bytes = fs::read(&abs)
        .with_context(|| format!("failed to read scaffolded `{}`", abs.display()))?;
    let blob_oid = repo
        .blob(&bytes)
        .with_context(|| format!("failed to write blob for `{}`", rel.display()))?;
    // BORROW: `rel.to_string_lossy()` allocates only when the path
    // contains non-UTF-8 bytes (never the case under
    // `__threads__/<slug>/<NAME>.md` or the literal `.gitignore`);
    // the resulting `Cow` is consumed immediately into the entry's
    // owned byte vec.
    let path_str = rel.to_string_lossy();
    // CAST: blob length on a sane filesystem fits in `u32` (PI
    // template files are short markdown; `.gitignore` for a umbod
    // project is a handful of lines). A >4 GiB scaffolded file would
    // imply a bug elsewhere; truncation here would silently mismatch
    // the index entry's `file_size` against the blob.
    #[allow(clippy::cast_possible_truncation)]
    let file_size = bytes.len() as u32;
    let entry = git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        // EXPLICIT: `0o100_644` is the canonical git mode for a
        // regular non-executable file blob.
        mode: 0o100_644,
        uid: 0,
        gid: 0,
        file_size,
        id: blob_oid,
        flags: 0,
        flags_extended: 0,
        path: path_str.as_bytes().to_vec(),
    };
    scratch
        .add(&entry)
        .with_context(|| format!("failed to stage `{}` in scratch index", rel.display()))?;
    Ok(())
}

/// Selectively stage and commit the scaffolded PI files (and
/// optionally `.gitignore`) on the current branch — which `run_init`
/// calls while `HEAD` points at `main`. Returns the new commit's
/// `Oid`.
///
/// Builds the commit tree from a scratch [`git2::Index`] seeded from
/// `HEAD`'s tree (when one exists) and overlays only the four PI
/// files (plus `.gitignore` when `include_gitignore` is true) via
/// `repo.blob` + a manual [`git2::IndexEntry`]. This selective
/// approach mirrors `commands::pi::ack`'s `commit_pending_pi_edits` so
/// any unrelated content already staged in the user's on-disk index
/// cannot leak into the scaffold commit's tree. The user's on-disk
/// index is not touched; a subsequent manual `git commit` still sees
/// whatever they had staged.
///
/// libgit2's [`Repository::commit`] does NOT run git hooks — see the
/// module-level note on hook bypass.
fn commit_scaffold_on_main(
    repo: &Repository,
    slug: &str,
    include_gitignore: bool,
    author: Option<&AuthorOverride>,
) -> Result<git2::Oid> {
    // The four PI-file paths, relative to the project root. These are
    // the only entries we overlay onto the scratch index.
    let topic_rel = Path::new("__threads__").join(slug);
    let workdir = repo
        .workdir()
        .ok_or_else(|| anyhow!("repository has no workdir; cannot stage PI files"))?;

    // Parent commit is `None` only on a truly empty repo (no `HEAD`).
    // The expected production case is a project with at least one
    // commit on `main`; the empty-repo branch is defensive.
    let head_tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
    let mut scratch = git2::Index::new().context("failed to create scratch index")?;
    if let Some(tree) = &head_tree {
        scratch
            .read_tree(tree)
            .context("failed to seed scratch index from HEAD tree")?;
    }

    for name in PI_FILE_NAMES {
        let rel = topic_rel.join(name);
        stage_workdir_path(repo, &mut scratch, workdir, &rel)?;
    }
    if include_gitignore {
        // EXPLICIT: only overlay `.gitignore` when
        // `ensure_gitignore_entries` actually modified the file. A
        // no-op gitignore on re-run for a sibling topic must not
        // re-stage `.gitignore` (the on-disk content is identical to
        // HEAD's tree entry, so the scratch-index commit would still
        // succeed, but skipping the stage avoids needless blob writes
        // and keeps the commit minimal).
        stage_workdir_path(repo, &mut scratch, workdir, Path::new(".gitignore"))?;
    }

    let tree_oid = scratch
        .write_tree_to(repo)
        .context("failed to write tree from scratch index")?;
    let tree = repo
        .find_tree(tree_oid)
        .context("failed to look up tree for scaffold commit")?;

    // Attribute the scaffold commit to the PI's git identity (`user.*`),
    // falling back to the synthetic `umbod` identity when unset so init
    // never fails in a repo without a configured git identity.
    let sig = crate::identity::pi_signature(repo, author)?;

    let parent_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let message = format_message(CommitType::Feat, slug, "scaffold topic");
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create scaffold commit on main")?;

    // Refresh the on-disk index so it tracks the four PI files we just
    // committed. Without this, `git status` (and any subsequent
    // `repo.statuses` call inside this process — e.g. a re-run of
    // `umbod init` for a sibling topic) would report the four paths as
    // INDEX_DELETED relative to the new HEAD tree, mis-flagging the
    // tree as "dirty". We only `add_path` the four scaffolded files,
    // not `add_all`, so any unrelated content already in the user's
    // on-disk index from prior staging is preserved.
    let mut on_disk_index = repo
        .index()
        .context("failed to load on-disk index for refresh")?;
    for name in PI_FILE_NAMES {
        let rel = topic_rel.join(name);
        on_disk_index
            .add_path(&rel)
            .with_context(|| format!("failed to refresh on-disk index for `{}`", rel.display()))?;
    }
    if include_gitignore {
        let rel = Path::new(".gitignore");
        on_disk_index
            .add_path(rel)
            .with_context(|| format!("failed to refresh on-disk index for `{}`", rel.display()))?;
    }
    on_disk_index
        .write()
        .context("failed to write refreshed on-disk index")?;

    Ok(oid)
}
