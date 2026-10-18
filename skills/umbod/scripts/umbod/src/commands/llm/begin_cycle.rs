//! `umbod begin-cycle <topic> [--resume] [--abort-prior]` — open a new cycle.
//!
//! Step 2 of the cmd-llm-cycle leaf. Atomically:
//!
//! 1. Checks out `topic/<slug>` if HEAD is not already on it (gates on a
//!    clean tracked tree; refuses with `E_REFUSED` if dirty). This replaces
//!    the former hard refusal so agents running on `main` no longer need to
//!    manually switch branches before calling `begin-cycle`.
//! 2. Detects an open prior cycle via [`detect_orphan_cycle`] (no close
//!    commit, no tag; see [`crate::cycles::cycle_seal`]). Without
//!    `--resume` or `--abort-prior` this refuses with a fact-only
//!    diagnostic naming the open cycle directory. A finalized cycle is
//!    never an open cycle, whether or not its tag exists locally.
//! 3. With `--abort-prior`: deletes the open cycle directory before
//!    continuing. Refused for a cycle that is not open.
//! 4. With `--resume`: continues writing into the open cycle directory;
//!    no fresh dir is created. It keeps its original cycle number.
//! 5. Otherwise: allocates `allocate_cycle_number(topic, repo)` (one past the highest
//!    number used by a directory, tag or hash ref) and creates the
//!    `cycles/cycle-NNN/` directory. A fresh cycle (everything but
//!    `--resume` of an open cycle) is gated first: the topic's STATUS,
//!    re-read after checkout and sync, must be `active` or `pi-reviewed`
//!    with no open hard question, the eligibility `umbod next` applies.
//! 6. Snapshots the four PI files into
//!    `refs/umbod/snapshots/<slug>/<NNN>` via [`write_pi_snapshot`].
//! 7. Prints the cycle number, branch, and manifest paths the LLM will
//!    consume during the cycle (the same manifest shape `umbod next`
//!    surfaces at selection time).
//!
//! Refusing on an open cycle keeps the cycle FSM monotone: every
//! numbered cycle on disk is either finalized or explicitly continued or
//! discarded. The LLM does not silently overwrite a partial cycle.
//!
//! The branch precondition is the moment misalignment actually matters:
//! cycle artifacts about to be written go to whichever tree HEAD points
//! at. Catching the mismatch here (rather than in `umbod validate`) keeps
//! the validate surface to pure content/filesystem invariants, so PI
//! commits from `main` no longer trip the pre-commit hook.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commits::CommitType;
use crate::cycles::{
    create_cycle_dir, cycle_dir_name, cycle_dir_path, cycle_seal, detect_orphan_cycle, latest_cycle,
    allocate_cycle_number, render_worklog_template, CycleSeal,
};
use crate::git_ops::{checkout_topic_branch, merge_no_ff, write_pi_snapshot, MergeOptions, MergeOutcome};
use crate::identity::{agent_signature, AuthorOverride};
use crate::state::{can_transition, parse_status, write_status, TopicState, Trigger, PI_FILES};
use crate::topics::{load_topic, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// JSON output schema for `begin-cycle`.
///
/// Carries the cycle number assigned, the topic branch, and the
/// per-cycle manifest paths the LLM is expected to read during the
/// cycle. `resumed` distinguishes "started fresh" (`false`) from
/// "took ownership of an orphan" (`true`).
#[derive(Debug, Clone, Serialize)]
pub struct BeginCycleOutput {
    /// Topic slug.
    pub topic: String,
    /// Cycle number that was opened.
    pub cycle: u32,
    /// `topic/<slug>` branch name. `begin-cycle` checks out this branch
    /// before any cycle mutation, so HEAD is on it by the time the LLM
    /// starts the cycle.
    pub branch: String,
    /// Absolute path to `cycles/cycle-NNN/` for the LLM to write into.
    pub cycle_dir: PathBuf,
    /// Manifest paths for the cycle (at minimum the four PI files;
    /// matches the selection contract for cycle continuity).
    pub manifest_paths: Vec<PathBuf>,
    /// `true` when the cycle is a `--resume` of an orphan; `false` for
    /// a freshly allocated cycle number.
    pub resumed: bool,
}

/// Run the `umbod begin-cycle` command end-to-end (no author override).
///
/// Back-compat shim for tests: delegates to [`run_begin_cycle_as`] with
/// `author = None` so existing test call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_begin_cycle_as`].
#[allow(dead_code)]
pub fn run_begin_cycle(
    project_root: &Path,
    topic: &str,
    resume: bool,
    abort_prior: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_begin_cycle_as(project_root, topic, resume, abort_prior, None, mode, color)
}

/// Run the `umbod begin-cycle` command end-to-end with an optional author
/// override.
///
/// `project_root` is the project's git root; `topic` is the slug. The
/// handler loads the named topic (siblings are never parsed), checks out
/// `topic/<slug>` (or refuses if the tracked tree is dirty), runs the
/// orphan check, and dispatches to the resume / fresh path. The PI
/// snapshot ref is written before the function returns so a finish-cycle
/// drift check has something to compare against.
///
/// The fresh-cycle gate runs after the checkout, the PI-branch sync and
/// the orphan decision, and before any cycle directory, WORKLOG, snapshot
/// or STATUS write. When it refuses, the checkout and the sync have
/// already happened: HEAD is on `topic/<slug>` and PI activity is merged
/// in, which are the only effects left behind.
///
/// `author` overrides the commit author for all cycle-path commits
/// (merge commit, snapshot ref). When `None`, the identity is resolved
/// from `umbod.agent.*` git config, falling back to the synthetic umbod
/// identity.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `topic` is not present under `__threads__/`;
/// - opening the git repository fails;
/// - the working tree has uncommitted tracked changes, including when
///   HEAD is already on `topic/<slug>` and the PI-branch sync would
///   rewrite them (`E_REFUSED`/7);
/// - `topic/<slug>` branch does not exist (`E_REFUSED`/7);
/// - `topic/<slug>` is checked out in another worktree, or the sync
///   would move a branch another worktree holds (`E_REFUSED`/7);
/// - orphan detection fails (I/O reading the cycles dir);
/// - an orphan exists and neither `--resume` nor `--abort-prior` was
///   passed (the structured-refusal path);
/// - the cycle would be fresh and the topic's STATUS is not `active` /
///   `pi-reviewed`, or the topic has an open hard question
///   (`E_REFUSED`/7, see [`fresh_cycle_gate`]); `--resume` of an open
///   cycle is not gated, and the refusal precedes `--abort-prior`'s
///   discard;
/// - directory creation, file enumeration, or snapshot ref write fails.
pub fn run_begin_cycle_as(
    project_root: &Path,
    topic: &str,
    resume: bool,
    abort_prior: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    if resume && abort_prior {
        return Err(UmbodError::InvalidArgument(
            "--resume and --abort-prior are mutually exclusive; pick one".to_string(),
        )
        .into());
    }

    let loaded = load_topic(project_root, topic).map_err(UmbodError::from)?;
    let resolved = &loaded;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    // ---- Branch alignment ------------------------------------------------
    // Check out `topic/<slug>` if HEAD is not already there. The checkout
    // gates on a clean tracked tree (same policy as `create_topic_branch`)
    // and refuses with `UmbodError::Refused` (`E_REFUSED`/7) on any dirty
    // tracked file. Untracked files (e.g. a partial `cycles/cycle-NNN/`)
    // are preserved. This step runs before any cycle-dir or snapshot
    // mutation so all downstream artifacts land on the correct branch.
    checkout_topic_branch(&repo, &resolved.slug)?;

    // Resolve the agent identity once — shared across merge + snapshot.
    let sig = agent_signature(&repo, author)
        .with_context(|| "begin-cycle: failed to resolve agent commit signature")?;

    // Resolve the configured PI branch once — used as the merge SOURCE
    // and in every advisory/diagnostic below.
    let pi_branch = crate::git_ops::working_branch(&repo);

    // ---- Cycle-boundary sync: pull PI branch into topic ------------------
    //
    // Symmetric counterpart to the merge-back step in `finish-cycle`:
    // before any cycle-dir mutation, fast-forward (or merge-commit)
    // any PI activity that landed on the PI branch since the last cycle
    // into the topic branch. The worker sees its current cycle on top of
    // the freshest PI state.
    //
    // `ff_when_possible: true` because the typical shape is "PI
    // committed once on the PI branch, topic has done nothing yet" —
    // strictly ff-able. On real divergence the helper materialises a
    // merge commit. Conflicts surface as a typed `MergeConflict { paths }`
    // which we render into a `UmbodError::Conflict` diagnostic that
    // names the offending paths.
    let topic_branch = format!("topic/{slug}", slug = resolved.slug);
    match merge_no_ff(
        &repo,
        &pi_branch,
        &topic_branch,
        MergeOptions {
            ff_when_possible: true,
            commit_message_template: Some(format!(
                "Merge {pi_branch} into {topic_branch} (begin-cycle sync)"
            )),
        },
        &sig,
    )
    .with_context(|| format!("begin-cycle: failed to sync `{pi_branch}` into `{topic_branch}`"))?
    {
        Ok(MergeOutcome::FastForwarded) => {
            eprintln!(
                "umbod: begin-cycle: fast-forwarded `{topic_branch}` with new \
                 PI activity from `{pi_branch}`"
            );
        }
        Ok(MergeOutcome::MergeCommitMade { oid }) => {
            eprintln!(
                "umbod: begin-cycle: merged `{pi_branch}` into `{topic_branch}` ({oid})"
            );
        }
        Ok(MergeOutcome::NoOp) => {
            // EXPLICIT: silent continuation — `{pi_branch}` hasn't moved
            // since the last cycle synced it; nothing to advertise.
        }
        Err(conflict) => {
            let paths_joined = conflict
                .paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(UmbodError::Conflict(format!(
                "begin-cycle: merging `{pi_branch}` into `{topic_branch}` has conflicting \
                 changes in {paths_joined}; neither branch was moved"
            ))
            .into());
        }
    }

    // ---- Orphan handling --------------------------------------------------
    let orphan = detect_orphan_cycle(resolved, &repo)
        .with_context(|| format!("orphan-cycle probe failed for topic `{topic}`"))?;
    if let (Some(n), false, false) = (orphan, resume, abort_prior) {
        // EXPLICIT: refuse with the open cycle's path and the git facts
        // that make it open. The text states the fault only; it names no
        // flag or command as a remedy.
        let path = cycle_dir_path(resolved, n);
        return Err(UmbodError::Refused(format!(
            "{topic} cycle-{n:03} is open: no close commit and no tag {tag} \
             (directory `{path}`)",
            tag = crate::git_ops::cycle_tag_name(&resolved.slug, n),
            path = path.display(),
        ))
        .into());
    }

    // ---- STATUS re-parse and fresh-cycle gate ------------------------------
    // Re-read from disk because the checkout and the sync above may have
    // advanced STATUS past the enumerate-time snapshot. Hoisted ahead of
    // every cycle write (including `--abort-prior`'s discard) so the gate
    // decides on the current state and the pi-reviewed consumption below
    // reuses this parse. Only `--resume` of an Open cycle skips the gate:
    // that cycle already exists, and a crashed finish may have left an
    // uncommitted `needs-pi-review` STATUS or an in-cycle hard question.
    let status_path = resolved.status_path.clone();
    let (cur_status, body) = parse_status(&status_path)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to parse STATUS.md for topic `{topic}`"))?;
    if !(resume && orphan.is_some()) {
        let current = Topic { status: cur_status.clone(), ..resolved.clone() };
        fresh_cycle_gate(&current)?;
    }

    let (cycle_n, resumed) = match (orphan, resume, abort_prior) {
        (Some(_), false, false) => unreachable!("refused above"),
        (Some(n), true, false) => (n, true),
        (Some(n), false, true) => {
            abort_orphan_dir(resolved, &repo, n)?;
            (allocate_cycle_number(resolved, &repo)?, false)
        }
        (None, true, false) => {
            // EXPLICIT: --resume with no orphan is a no-op; treat it as
            // a fresh begin so the LLM does not have to re-issue the
            // command.
            (allocate_cycle_number(resolved, &repo)?, false)
        }
        (None, false, true) => {
            // EXPLICIT: --abort-prior with no orphan is a no-op too;
            // mirrors the --resume case.
            (allocate_cycle_number(resolved, &repo)?, false)
        }
        (None, false, false) => (allocate_cycle_number(resolved, &repo)?, false),
        (_, true, true) => unreachable!("guarded above"),
    };

    // ---- Cycle directory --------------------------------------------------
    let cycle_dir = if resumed {
        cycle_dir_path(resolved, cycle_n)
    } else {
        create_cycle_dir(resolved, cycle_n)
            .with_context(|| format!("failed to create cycle dir for topic `{topic}`"))?
    };

    // ---- WORKLOG template (fresh cycles only) -----------------------------
    // A freshly created cycle dir gets a writable WORKLOG.md skeleton so the
    // agent has somewhere to write during the cycle without first creating
    // the file itself. `--resume` takes ownership of an existing (possibly
    // hand-edited) orphan dir via the `resumed` branch above — no new
    // directory was created, so this must NOT run and must NOT overwrite
    // whatever is already on disk. `worklog_rel` is `Some` (the path staged
    // for the commit below) only on the fresh-cycle path.
    let worklog_rel: Option<PathBuf> = if resumed {
        None
    } else {
        let worklog_path = cycle_dir.join("WORKLOG.md");
        let rendered = render_worklog_template(&resolved.slug, cycle_n);
        fs::write(&worklog_path, rendered.as_bytes()).with_context(|| {
            format!(
                "failed to write WORKLOG template to `{}`",
                worklog_path.display()
            )
        })?;
        set_worklog_writable(&worklog_path).with_context(|| {
            format!(
                "failed to set writable mode on `{}`",
                worklog_path.display()
            )
        })?;
        Some(
            Path::new("__threads__")
                .join(&resolved.slug)
                .join("cycles")
                .join(cycle_dir_name(cycle_n))
                .join("WORKLOG.md"),
        )
    };

    // ---- PI snapshot ref --------------------------------------------------
    write_topic_pi_snapshot(&repo, resolved, cycle_n, &sig)
        .with_context(|| format!("failed to write PI snapshot for topic `{topic}` cycle-{cycle_n:03}"))?;

    // ---- Consume pi-reviewed ----------------------------------------------
    // A `pi-reviewed` topic is selection-eligible because the PI ran `umbod ack`;
    // beginning a cycle is the point where the LLM incorporates that input,
    // so consume the state back to `active` (FSM edge `CycleStarted`). Done
    // AFTER the snapshot write so the snapshot baseline records the
    // `pi-reviewed` STATUS. The working-tree flip to `active` is then
    // committed immediately via `commit_paths` so it survives a
    // sub-agent's `git checkout -- STATUS.md`; finish-cycle later reads
    // STATUS expecting `active`, not the stale `pi-reviewed` an uncommitted
    // write would leave behind. Uses the STATUS parsed before the gate.
    //
    // The fresh-cycle WORKLOG template (`worklog_rel`, if any) rides along
    // in this same commit when it fires, so a fresh begin that also
    // consumes `pi-reviewed` produces one commit, not two.
    let mut worklog_committed = false;
    if cur_status.state == TopicState::PiReviewed {
        let to = can_transition(cur_status.state, Trigger::CycleStarted).map_err(|e| {
            UmbodError::Refused(format!(
                "begin-cycle: cannot consume pi-reviewed for `{topic}`: {e}"
            ))
        })?;
        let mut next = cur_status;
        next.state = to;
        write_status(&status_path, &next, &body)
            .map_err(UmbodError::from)
            .with_context(|| format!("failed to write STATUS.md for topic `{topic}`"))?;

        let mut rel_paths = vec![Path::new("__threads__").join(&resolved.slug).join("STATUS.md")];
        if let Some(ref worklog_path) = worklog_rel {
            rel_paths.push(worklog_path.clone());
        }
        commit_paths(
            project_root,
            &resolved.slug,
            &rel_paths,
            &sig,
            CommitType::Chore,
            "consume pi-reviewed",
        )
        .with_context(|| format!("failed to commit pi-reviewed flip for topic `{topic}`"))?;
        worklog_committed = worklog_rel.is_some();
    }

    // ---- Commit the WORKLOG template if it wasn't already committed above --
    // Guarantees every fresh cycle gets a tracked, committed WORKLOG.md
    // regardless of the topic's STATUS state — the `consume pi-reviewed`
    // commit above only fires when the topic happened to be
    // `pi-reviewed`, so this is the fallback for the (more common) case
    // where it doesn't.
    if !worklog_committed {
        if let Some(worklog_path) = worklog_rel.clone() {
            commit_paths(
                project_root,
                &resolved.slug,
                &[worklog_path],
                &sig,
                CommitType::Chore,
                &format!("write WORKLOG template for cycle-{cycle_n:03}"),
            )
            .with_context(|| {
                format!("failed to commit WORKLOG template for topic `{topic}` cycle-{cycle_n:03}")
            })?;
        }
    }

    // ---- Output -----------------------------------------------------------
    let manifest_paths = build_manifest_paths(resolved, cycle_n);
    let output = BeginCycleOutput {
        topic: resolved.slug.clone(),
        cycle: cycle_n,
        branch: format!("topic/{slug}", slug = resolved.slug),
        cycle_dir,
        manifest_paths,
        resumed,
    };

    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string_pretty(&output)
            .context("failed to serialize begin-cycle output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("begin-cycle topic {t}", t = output.topic);
        let resumed_label = if output.resumed { " (resumed orphan)" } else { "" };
        let details_human = format!(
            "cycle-{cycle:03}{resumed_label}",
            cycle = output.cycle,
        );
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "begin-cycle",
                topic: Some(topic),
                verb_object: &verb_object,
                details_human: &details_human,
                details_json: serde_json::Value::Null,
                mode,
                color,
                transition: None,
                details_cap: None,
            }),
        );
        println!("  branch: {}", output.branch);
        println!("  cycle dir: {}", output.cycle_dir.display());
        println!("  manifest:");
        for p in &output.manifest_paths {
            println!("    - {}", p.display());
        }
    }
    Ok(())
}

/// Refuse to open a fresh cycle for a topic `umbod next` would not select.
///
/// The rules mirror [`crate::selection::topic_eligibility`]: only `active`
/// and `pi-reviewed` topics are eligible, and only with no open hard
/// question (soft and answered questions never refuse). The text is
/// written here rather than borrowed from selection's reason strings,
/// which are PI-facing workflow hints; a refusal states the fault only and
/// names no command or flag. A `QUESTIONS.md` that fails to parse counts as
/// no open hard question, the same permissive fallback selection uses, so a
/// malformed file cannot wedge a begin that `next` would offer.
///
/// `topic` must carry the STATUS parsed after checkout and sync, not the
/// enumerate-time snapshot.
///
/// # Errors
///
/// [`UmbodError::Refused`] (`E_REFUSED`/7) when the state is not `active` /
/// `pi-reviewed`, or when open hard questions remain (their ids are named).
fn fresh_cycle_gate(topic: &Topic) -> Result<(), UmbodError> {
    let state = topic.status.state;
    // EXHAUSTIVE: a new TopicState must decide here whether it may open a cycle.
    match state {
        TopicState::Active | TopicState::PiReviewed => {}
        TopicState::NeedsPiReview
        | TopicState::Blocked
        | TopicState::Paused
        | TopicState::Stalled
        | TopicState::Closed => {
            return Err(UmbodError::Refused(format!(
                "topic {slug} is {state}; begin-cycle starts a cycle only from active or pi-reviewed",
                slug = topic.slug,
            )));
        }
    }
    // Same predicate as `state::count_open_hard_questions`, keeping the ids.
    let open_hard: Vec<String> = crate::questions::parse_questions(&topic.questions_path)
        .map(|qs| qs.into_iter().filter(|q| q.is_open_hard()).map(|q| q.id).collect())
        .unwrap_or_default();
    if open_hard.is_empty() {
        return Ok(());
    }
    Err(UmbodError::Refused(format!(
        "topic {slug} has open hard question(s): {ids}",
        slug = topic.slug,
        ids = open_hard.join(", "),
    )))
}

/// Discard an open cycle directory in-place.
///
/// Used by [`run_begin_cycle`] when the caller passed `--abort-prior`.
/// Defensive: [`detect_orphan_cycle`] only reports an
/// [`CycleSeal::Open`] cycle, but this helper re-classifies the cycle
/// itself so that no future caller can delete a finalized one through it.
///
/// # Errors
///
/// - [`UmbodError::Refused`] when the cycle is not [`CycleSeal::Open`]
///   (the directory is left untouched).
/// - [`anyhow::Error`] when the seal cannot be determined or the cycle
///   directory cannot be removed.
fn abort_orphan_dir(topic: &Topic, repo: &Repository, cycle: u32) -> Result<()> {
    let dir = cycle_dir_path(topic, cycle);
    if !dir.exists() {
        return Ok(());
    }
    // Same lock `finish-cycle` holds: a mid-flight finish-cycle's cycle
    // still classifies as Open, so the seal alone cannot protect it.
    let _lock = crate::commands::llm::abort_cycle::lock_cycle_or_refuse(topic, cycle)?;
    let seal = cycle_seal(topic, repo, cycle)
        .with_context(|| format!("failed to classify cycle-{cycle:03} of `{}`", topic.slug))?;
    // EXHAUSTIVE: only `Open` may be discarded; both sealed variants refuse.
    match seal {
        CycleSeal::Open => {}
        CycleSeal::Finalized { .. } | CycleSeal::CommittedUnsealed => {
            return Err(UmbodError::Refused(format!(
                "{slug} cycle-{cycle:03} is not open; its directory `{path}` is not removed",
                slug = topic.slug,
                path = dir.display(),
            ))
            .into());
        }
    }
    // Best-effort flip back to writable so `remove_dir_all` can unlink
    // any read-only cycle artifacts.
    relax_readonly(&dir);
    fs::remove_dir_all(&dir).with_context(|| {
        format!(
            "failed to discard open cycle dir `{}`",
            dir.display()
        )
    })?;
    Ok(())
}

/// Walk `dir` and clear the read-only bit on every regular file so a
/// subsequent `remove_dir_all` can unlink them.
///
/// Errors are silently ignored — this is a best-effort hint to the
/// platform; if it fails the subsequent `remove_dir_all` will surface
/// a typed error to the caller.
fn relax_readonly(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_dir() {
                relax_readonly(&path);
            } else if let Ok(perms) = fs::metadata(&path).map(|m| m.permissions()) {
                let mut perms = perms;
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(&path, perms);
            }
        }
    }
}

/// Stage `rel_paths` (repo-relative) and commit them on HEAD.
///
/// The canonical durable-commit primitive for begin-cycle: any mutation
/// that must survive a sub-agent's `git checkout -- <path>` goes through
/// this helper rather than a bare filesystem write. Re-opens the
/// repository at `project_root` so the index points at the right
/// worktree even if the caller's `Repository` handle was opened
/// elsewhere.
///
/// Used for the `consume pi-reviewed` STATUS flip (optionally combined
/// with the fresh-cycle WORKLOG template in the same commit) and for the
/// standalone WORKLOG-template commit when no STATUS flip fires.
///
/// ## Scope discipline
///
/// This is a thin wrapper over [`crate::git_ops::commit_scoped`] rather
/// than a hand-rolled `scoped.index()` + `write_tree()` (its shape
/// before this migration). The prior shape built the commit tree from
/// the LIVE on-disk index: `index.write_tree()` serialises the *entire*
/// index, so a file the PI/worker `git add`-ed but never named to
/// `umbod` — reachable whenever HEAD is already on `topic/<slug>` when
/// `begin-cycle` runs, which is the normal steady-state worker flow —
/// rode silently into the protocol commit. `commit_scoped` builds the
/// tree from a fresh scratch index seeded from `HEAD` instead, so only
/// `rel_paths` can ever appear in the resulting tree; unrelated staged
/// content stays staged and uncommitted, which is what the PI/worker
/// meant by not naming it. This is an intentional behaviour change, not
/// a refactor — see `begin_cycle_ignores_unrelated_staged_changes` in
/// `tests/cmd_begin_cycle.rs` for the coverage.
///
/// `commit_scoped` returns `Ok(None)` only when `paths` is empty; both
/// call sites here always pass a non-empty `rel_paths`, so a `None`
/// here means a caller regression and is turned into a loud error
/// rather than papered over with a sentinel `Oid`.
///
/// libgit2 commits do not run hooks; this matches the bypass used
/// throughout the `llm` command family for cycle-boundary commits.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 failure surfaced by
/// [`crate::git_ops::commit_scoped`] (open, index, tree, commit), or
/// when it returns `None` for this non-empty `rel_paths` call (caller
/// regression).
fn commit_paths(
    project_root: &Path,
    slug: &str,
    rel_paths: &[PathBuf],
    sig: &git2::Signature<'_>,
    commit_type: CommitType,
    summary: &str,
) -> Result<git2::Oid> {
    let scoped = Repository::open(project_root).with_context(|| {
        format!(
            "failed to re-open repo at `{}` for commit",
            project_root.display()
        )
    })?;
    crate::git_ops::commit_scoped(&scoped, rel_paths, sig, commit_type, slug, summary)
        .with_context(|| format!("failed to create scoped commit for topic `{slug}`"))?
        .ok_or_else(|| {
            anyhow!(
                "commit_paths: commit_scoped returned no commit for a non-empty path list \
                 (topic `{slug}`, {n} path{plural}) — this is a caller regression, not an \
                 empty-paths no-op",
                n = rel_paths.len(),
                plural = if rel_paths.len() == 1 { "" } else { "s" },
            )
        })
}

/// Set `path`'s mode to `0o644` (rw-r--r--) on Unix, or clear the
/// read-only bit on other platforms.
///
/// The fresh-cycle WORKLOG.md template must stay writable — unlike the
/// sealed HANDOFF/ARTIFACTS/WORKLOG trio `finish-cycle` writes at the end
/// of a cycle (see [`crate::cycles::write_cycle_files`]'s read-only
/// chmod), this file is meant for the agent to keep editing throughout
/// the cycle. `fs::write` alone would leave the mode subject to the
/// process umask; this makes it deterministic.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any I/O failure reading or writing the
/// file's permissions.
#[cfg(unix)]
fn set_worklog_writable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut perms = fs::metadata(path)
        .with_context(|| format!("failed to stat `{}`", path.display()))?
        .permissions();
    // CAST: 0o644 is a fixed POSIX file-mode constant (rw-r--r--); not
    // arithmetic, so no truncation/lossless concerns.
    perms.set_mode(0o644);
    fs::set_permissions(path, perms)
        .with_context(|| format!("failed to chmod `{}`", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_worklog_writable(path: &Path) -> Result<()> {
    let mut perms = fs::metadata(path)
        .with_context(|| format!("failed to stat `{}`", path.display()))?
        .permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(path, perms)
        .with_context(|| format!("failed to chmod `{}`", path.display()))?;
    Ok(())
}

/// Read the four PI files from `topic.root` and write them to the
/// snapshot ref `refs/umbod/snapshots/<slug>/<NNN>`.
///
/// `sig` is forwarded to [`write_pi_snapshot`] as both author and committer
/// on the snapshot commit.
fn write_topic_pi_snapshot(
    repo: &Repository,
    topic: &Topic,
    cycle: u32,
    sig: &git2::Signature<'_>,
) -> Result<()> {
    let mut entries: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(PI_FILES.len());
    for name in PI_FILES {
        let p = topic.root.join(name);
        let bytes = match fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                return Err(anyhow!(
                    "failed to read PI file `{}`: {e}",
                    p.display()
                ))
            }
        };
        entries.push((PathBuf::from(name), bytes));
    }
    let refs: Vec<(&Path, Vec<u8>)> = entries
        .iter()
        .map(|(p, b)| (p.as_path(), b.clone()))
        .collect();
    write_pi_snapshot(repo, &topic.slug, cycle, &refs, sig)
        .map_err(|e| anyhow!("snapshot ref write failed: {e}"))?;
    Ok(())
}

/// Build the per-cycle manifest path list — the four PI files plus the
/// previous cycle's HANDOFF / WORKLOG when present.
fn build_manifest_paths(topic: &Topic, current_cycle: u32) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::with_capacity(8);
    out.push(topic.status_path.clone());
    out.push(topic.intent_path.clone());
    out.push(topic.questions_path.clone());
    out.push(topic.inbox_path.clone());
    if current_cycle > 0 {
        // EXPLICIT: only point at a prior cycle when one exists; cycle 0
        // has no predecessor on disk.
        if let Ok(Some(latest_n)) = latest_cycle(topic) {
            // For a fresh begin (current_cycle == latest_n + 1) we want
            // latest_n; for a resumed begin (current_cycle == latest_n)
            // we want latest_n - 1 (the cycle before the orphan we are
            // resuming).
            let prior = if current_cycle == latest_n {
                latest_n.saturating_sub(1)
            } else {
                latest_n
            };
            let prior_dir = cycle_dir_path(topic, prior);
            if prior_dir.is_dir() {
                out.push(prior_dir.join("HANDOFF.md"));
                out.push(prior_dir.join("WORKLOG.md"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Repo with one topic whose `cycle-000` has HANDOFF/ARTIFACTS/WORKLOG
    /// committed in HEAD and no close commit: `CommittedUnsealed` until a
    /// tag is planted.
    fn committed_cycle_fixture() -> (tempfile::TempDir, Repository, Topic) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let topic_dir = dir.path().join("__threads__").join("alpha");
        let cycle_dir = topic_dir.join("cycles").join("cycle-000");
        fs::create_dir_all(&cycle_dir).unwrap();
        fs::write(
            topic_dir.join("STATUS.md"),
            "---\ntopic: alpha\nstate: active\npriority: normal\nreview_cadence: per-cycle\n\
             stall_threshold: 3\nescalation_reason: null\nproposed_resolution: false\n---\nbody\n",
        )
        .unwrap();
        for name in ["INTENT.md", "INBOX.md", "QUESTIONS.md"] {
            fs::write(topic_dir.join(name), "x\n").unwrap();
        }
        for name in ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"] {
            fs::write(cycle_dir.join(name), "committed\n").unwrap();
        }
        let mut idx = repo.index().unwrap();
        idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None).unwrap();
        idx.write().unwrap();
        let tree = repo.find_tree(idx.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("t", "t@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "manual: commit cycle-000", &tree, &[])
            .unwrap();
        drop(tree);
        let topic = crate::topics::enumerate_topics(dir.path())
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        (dir, repo, topic)
    }

    /// NEW: `abort_orphan_dir` re-classifies the cycle itself and refuses
    /// anything that is not Open, leaving the directory untouched.
    #[test]
    fn abort_orphan_dir_refuses_committed_unsealed_and_finalized() {
        let (_dir, repo, topic) = committed_cycle_fixture();
        let handoff = cycle_dir_path(&topic, 0).join("HANDOFF.md");

        // CommittedUnsealed: files in HEAD, no close commit, no tag.
        let err = abort_orphan_dir(&topic, &repo, 0).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<UmbodError>(),
            Some(UmbodError::Refused(_))
        ));
        assert!(handoff.exists(), "refusal must leave the directory in place");

        // Finalized: plant the tag at HEAD.
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        crate::git_ops::tag_cycle(&repo, "alpha", 0, head.id()).unwrap();
        let err = abort_orphan_dir(&topic, &repo, 0).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<UmbodError>(),
            Some(UmbodError::Refused(_))
        ));
        assert!(handoff.exists(), "refusal must leave the directory in place");
    }
}
