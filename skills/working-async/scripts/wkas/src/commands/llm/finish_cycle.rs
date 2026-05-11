//! `wkas finish-cycle <topic> ...` — atomic cycle finalization.
//!
//! Step 3 of the cmd-llm-cycle leaf. Runs the design-plan
//! "finish-cycle" sequence end-to-end as one atomic unit guarded by a
//! per-topic flock at `<root>/__threads__/<slug>/.wkas/cycle.lock`:
//!
//! 0. **L3 honesty-contract gate.** Refuse on an untraced non-artifact
//!    working tree (see [`assert_clean_non_artifact_tree`]). The gate
//!    fires before any other side effect so the agent sees the refuse
//!    even if the cycle would otherwise succeed.
//! 1. Acquire the per-topic exclusive flock.
//! 2. Write the immutable HANDOFF / ARTIFACTS / WORKLOG triple via
//!    [`write_cycle_files`] (which chmods them read-only).
//! 3. Update STATUS frontmatter per the cadence policy:
//!    - `per-cycle` → `state: NeedsPiReview` always;
//!    - `on-milestones` → `state: NeedsPiReview` only when outcome ∈
//!      {Escalated, ProposedResolution, BlockedOnQuestions}.
//!
//!    Outcome side-effects also set `proposed_resolution: true` and the
//!    `escalation_reason` field where applicable.
//! 4. Update the persistent stall counter ([`classify_signal`] +
//!    [`increment_stall_counter`] / [`reset_stall_counter`]). When the
//!    counter reaches `stall_threshold`, flip `state: Stalled`.
//! 5. Best-effort roadmap update: for each `--roadmap-refs` entry, shell
//!    out to `dirtree-rdm.sh update <ref> done`. Failures are logged but
//!    do not abort finish-cycle.
//! 6. Stamp the cycle's immutability hash via [`store_cycle_hash`] so a
//!    later `wkas validate` can detect post-hoc edits to cycle files.
//! 7. Final commit `chore(<slug>): close cycle-NNN` via libgit2 (which
//!    does not run hooks; consistent with `commands::pi::init`). Also
//!    stages any `--artifacts` path that lies under
//!    `<project_root>/__reports__/<slug>/`; foreign-prefix or missing
//!    paths emit a one-line stderr warning and are skipped without
//!    aborting the cycle.
//! 8. Lightweight tag `cycle/<slug>/NNN` via [`tag_cycle`] unless
//!    `no_tag` is set.
//! 9. Drop the flock guard.
//!
//! Working assumption: the PI does not co-edit while a cycle is in
//! flight; drift detection was removed in favour of trust + post-cycle
//! visibility (see `wkas diff`). The begin-cycle snapshot ref is still
//! written and remains load-bearing for `wkas diff`'s after-the-fact
//! reconciliation, but is no longer consulted as a finish-cycle gate.
//!
//! The CLI variant in [`crate::cli::Command::FinishCycle`] carries owned
//! Strings and a [`PathBuf`]; [`FinishCycleArgs`] mirrors that shape so
//! the dispatch layer can hand its fields directly to [`run_finish_cycle`]
//! without per-call cloning. Inside `run_finish_cycle` we project to the
//! library-side [`crate::cycles::FinishCycleArgs`] (which borrows) for
//! the [`write_cycle_files`] call.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::CycleOutcome;
use crate::commits::{format_message, CommitType};
use crate::cycles::{
    cycle_dir_path, compute_cycle_dir_hash, latest_cycle, store_cycle_hash, write_cycle_files,
    FinishCycleArgs as LibFinishCycleArgs,
};
use crate::git_ops::{tag_cycle, GitSnapshotLoader};
use crate::integration::roadmap::{topic_has_roadmap, update_roadmap_node, RoadmapError};
use crate::state::{
    classify_signal, increment_stall_counter, parse_status, reset_stall_counter, write_status,
    ReviewCadence, SignalClass, TopicState,
};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::error::WkasError;

/// CLI-side, owned variant of finish-cycle inputs.
///
/// Mirrors [`crate::cli::Command::FinishCycle`] one-for-one so
/// [`crate::main::dispatch`] can populate it without per-call clones,
/// and so tests can construct it without juggling lifetimes. Internally
/// [`run_finish_cycle`] projects this into the library-side
/// [`crate::cycles::FinishCycleArgs`] (which borrows) for the
/// [`write_cycle_files`] call.
#[derive(Debug, Clone)]
pub struct FinishCycleArgs {
    /// Topic slug.
    pub topic: String,
    /// Cycle outcome (drives FSM transition + cadence policy).
    pub outcome: CycleOutcome,
    /// Concise next-cycle decision pointer recorded verbatim in HANDOFF.
    pub next_decision: String,
    /// Artifact paths (relative to the project root, by convention).
    pub artifacts: Vec<String>,
    /// `__roadmap__/` references touched this cycle. Used for the
    /// best-effort `dirtree-rdm` invocation.
    pub roadmap_refs: Vec<String>,
    /// Path to a worklog file authored during the cycle. Bytes are
    /// copied verbatim into `<cycle_dir>/WORKLOG.md`.
    pub worklog_file: PathBuf,
    /// Required when `outcome == Escalated`; surfaces in STATUS.
    pub escalation_reason: Option<String>,
    /// Skip the lightweight cycle tag (rare; crash-recovery only).
    pub no_tag: bool,
}

/// Structured JSON output of `wkas finish-cycle`.
#[derive(Debug, Clone, Serialize)]
pub struct FinishCycleOutput {
    /// Topic slug.
    pub topic: String,
    /// Cycle number that was finalized.
    pub cycle: u32,
    /// Outcome enum (kebab-case in JSON).
    pub outcome: CycleOutcome,
    /// Final FSM state after applying the cadence policy + stall counter.
    pub state: TopicState,
    /// New value of the stall counter after applying increment/reset.
    pub stall_counter: u32,
    /// `true` iff the topic flipped to `Stalled` because the counter
    /// reached `stall_threshold` during this finish-cycle.
    pub stalled: bool,
    /// `true` iff the lightweight cycle tag was created (i.e. `no_tag`
    /// was `false`).
    pub tagged: bool,
}

/// Run `wkas finish-cycle` end-to-end.
///
/// `project_root` is the project's git root (the working tree where
/// `__threads__/<slug>/` lives). Tests pass a `tempdir()` here.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - the topic is not present under `__threads__/`;
/// - opening the git repository fails;
/// - the L3 honesty-contract gate refuses on an untraced non-artifact
///   working tree — surfaces as [`WkasError::Refused`] (`E_REFUSED`,
///   exit 7); see [`assert_clean_non_artifact_tree`];
/// - acquiring the per-topic flock fails;
/// - no cycle has been opened (begin-cycle was never run);
/// - `outcome == Escalated` but `escalation_reason` is `None`;
/// - any of the cycle-file writes, STATUS write, immutability-hash
///   store, final commit, or tag-creation steps fails;
/// - reading an `--artifacts` file from disk for staging fails. Note
///   that an artifact path *outside* `__reports__/<slug>/` is NOT an
///   error — it is warned-and-skipped so the cycle still closes.
#[allow(clippy::too_many_lines)]
pub fn run_finish_cycle(args: &FinishCycleArgs, project_root: &Path) -> Result<FinishCycleOutput> {
    if matches!(args.outcome, CycleOutcome::Escalated) && args.escalation_reason.is_none() {
        return Err(anyhow!(
            "--outcome escalated requires --escalation-reason"
        ));
    }

    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let topic = topics
        .iter()
        .find(|t| t.slug == args.topic)
        .ok_or_else(|| anyhow!("topic `{}` not found under __threads__/", args.topic))?;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    // -- L3 gate: refuse on untraced non-artifact working-tree state -------
    //
    // The honesty contract requires every artifact to trace to a commit
    // hash. Before doing any work, enumerate the working tree and refuse
    // if any uncommitted, non-gitignored file lies outside the artifact
    // exemption set (`__reports__/<slug>/`, `__roadmap__/<slug>/`).
    // Reports under `__reports__/<slug>/` are auto-staged via
    // `--artifacts` later in this function; roadmap files under
    // `__roadmap__/<slug>/` are auto-staged by the roadmap-update step.
    // Everything else must be committed (or removed) by the agent
    // before finish-cycle.
    assert_clean_non_artifact_tree(&repo, &topic.slug)?;

    // -- 1. Per-topic exclusive flock ---------------------------------------
    let _lock_guard = acquire_cycle_lock(topic)?;

    // Resolve the cycle number — must equal the latest on-disk cycle
    // (begin-cycle created it; finish-cycle finalizes the same number).
    let cycle_n = latest_cycle(topic)
        .with_context(|| format!("failed to enumerate cycles for `{}`", args.topic))?
        .ok_or_else(|| {
            anyhow!(
                "no cycle directory found for topic `{}`; run `wkas begin-cycle` first",
                args.topic
            )
        })?;

    // -- 2. Write HANDOFF / ARTIFACTS / WORKLOG -----------------------------
    //
    // Working assumption: the PI does not co-edit while a cycle is in
    // flight, so no drift gate is applied here. The begin-cycle
    // snapshot ref is still written (load-bearing for `wkas diff`); it
    // is simply no longer consulted as a finish-cycle pre-condition.
    let loader = GitSnapshotLoader::new(&repo);

    let lib_args = LibFinishCycleArgs {
        next_decision: args.next_decision.as_str(),
        artifacts: args.artifacts.as_slice(),
        roadmap_refs: args.roadmap_refs.as_slice(),
        worklog_file: args.worklog_file.as_path(),
        outcome: args.outcome,
    };
    write_cycle_files(topic, cycle_n, lib_args)
        .with_context(|| format!("failed to write cycle files for cycle {cycle_n:03}"))?;

    // -- 3. STATUS update per cadence policy --------------------------------
    let (status, body) = parse_status(&topic.status_path).with_context(|| {
        format!(
            "failed to parse STATUS.md at `{}`",
            topic.status_path.display()
        )
    })?;
    let mut new_status = status;
    apply_cadence_and_outcome(&mut new_status, args);

    // -- 4. Stall counter ---------------------------------------------------
    let signal = classify_signal(&topic.root, &topic.slug, &loader)
        .with_context(|| format!("failed to classify PI signal for `{}`", args.topic))?;
    let counter_now =
        update_stall_counter(topic, args.outcome, &signal).with_context(|| {
            format!(
                "failed to update stall counter at `{}`",
                topic.root.join(".wkas").join("counter").display()
            )
        })?;
    let stalled = if matches!(new_status.state, TopicState::Stalled) {
        true
    } else if counter_now >= new_status.stall_threshold && counter_now > 0 {
        new_status.state = TopicState::Stalled;
        true
    } else {
        false
    };
    write_status(&topic.status_path, &new_status, &body).with_context(|| {
        format!(
            "failed to write STATUS.md at `{}`",
            topic.status_path.display()
        )
    })?;

    // -- 5. Roadmap update (best-effort) ------------------------------------
    update_roadmap_best_effort(project_root, &args.topic, &args.roadmap_refs, args.outcome);

    // -- 6. Cycle immutability hash -----------------------------------------
    let cycle_dir = cycle_dir_path(topic, cycle_n);
    let hash = compute_cycle_dir_hash(&cycle_dir)
        .with_context(|| format!("failed to compute cycle hash for cycle {cycle_n:03}"))?;
    store_cycle_hash(&repo, &topic.slug, cycle_n, &hash)
        .with_context(|| format!("failed to store cycle hash for cycle {cycle_n:03}"))?;

    // -- 7. Final commit `chore(<slug>): close cycle-NNN` -------------------
    let commit_oid =
        commit_close_cycle(&repo, project_root, topic, cycle_n, args.artifacts.as_slice())
            .with_context(|| format!("failed to commit close of cycle {cycle_n:03}"))?;

    // -- 8. Lightweight tag `cycle/<slug>/NNN` ------------------------------
    let tagged = !args.no_tag;
    if tagged {
        tag_cycle(&repo, &topic.slug, cycle_n, commit_oid)
            .with_context(|| format!("failed to tag cycle {cycle_n:03}"))?;
    }

    // -- 9. Drop flock guard (implicit at function exit) --------------------
    drop(_lock_guard);

    Ok(FinishCycleOutput {
        topic: topic.slug.clone(),
        cycle: cycle_n,
        outcome: args.outcome,
        state: new_status.state,
        stall_counter: counter_now,
        stalled,
        tagged,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Acquire an exclusive `flock` on `<topic.root>/.wkas/cycle.lock`.
///
/// Returns a guard whose `Drop` releases the lock. Mirrors the pattern
/// in [`crate::topics::append_inbox`] — the OS handle is cloned so the
/// guard owns an independent `File` while the caller can drop the
/// scope-bound handle.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any open / lock failure (most often
/// "another process holds the lock"; the design treats this as a refuse
/// rather than block-and-retry).
fn acquire_cycle_lock(topic: &Topic) -> Result<LockGuard> {
    use fs2::FileExt as _;

    let wkas_dir = topic.root.join(".wkas");
    fs::create_dir_all(&wkas_dir)
        .with_context(|| format!("failed to create `{}`", wkas_dir.display()))?;
    let path = wkas_dir.join("cycle.lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .with_context(|| format!("failed to open lock file `{}`", path.display()))?;
    file.try_lock_exclusive().map_err(|e| {
        anyhow!(
            "failed to acquire per-topic flock at `{}`: {e}; another `wkas` process is running",
            path.display()
        )
    })?;
    Ok(LockGuard(file))
}

/// RAII guard releasing the per-topic flock on drop.
struct LockGuard(fs::File);

impl Drop for LockGuard {
    fn drop(&mut self) {
        // Ignore failure: we are already on the unwind path and the OS
        // releases the lock when the process exits anyway.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

/// Refuse if the working tree has uncommitted, non-gitignored files
/// outside the artifact exemption set.
///
/// This is the L3 honesty-contract gate: every artifact must trace to
/// a commit hash, so finish-cycle refuses to close on a tree where the
/// agent left work uncommitted. The exemption set is:
///
/// - `__reports__/<slug>/**` — auto-staged via `--artifacts` later in
///   `commit_close_cycle` (these are *expected* to be uncommitted at
///   gate-time; the close commit picks them up);
/// - `__roadmap__/<slug>/**` — auto-staged by the roadmap-update step
///   when present;
/// - anything matching `.gitignore` — exempt by definition (untracked
///   exploratory state the PI deliberately ignored).
///
/// The check walks `git status` with `include_untracked(true)`,
/// `recurse_untracked_dirs(true)`, `include_ignored(false)`, then
/// filters paths against the two exemption prefixes. Submodules and
/// `.git/`-internal noise are excluded so a project that nests other
/// git repos still passes when its outer tree is clean.
///
/// On refusal, the diagnostic lists up to `MAX_REFUSAL_PATHS` offending
/// paths (truncated with `(... N more)` if longer), points at the
/// `committing-changes` skill for next steps, and surfaces as
/// [`WkasError::Refused`] (`E_REFUSED`, exit code 7) — same shape as
/// the begin-cycle branch-precondition refuse.
///
/// # Errors
///
/// - [`WkasError::Refused`] wrapping the offending-path list when the
///   tree has untraced non-artifact files;
/// - [`anyhow::Error`] from `Repository::statuses` for any libgit2
///   failure reading the working-tree status.
fn assert_clean_non_artifact_tree(repo: &Repository, slug: &str) -> Result<()> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true);
    let statuses = repo
        .statuses(Some(&mut opts))
        .context("failed to read git status for the finish-cycle L3 gate")?;

    let reports_prefix = format!("__reports__/{slug}/");
    let roadmap_prefix = format!("__roadmap__/{slug}/");
    let mut offenders: Vec<String> = Vec::new();
    for entry in statuses.iter() {
        let Some(raw_path) = entry.path() else {
            continue;
        };
        // Normalise to forward-slash form so prefix matching is
        // portable across platforms. `git2` already returns POSIX-style
        // separators, but normalising here is cheap and keeps the
        // contract explicit.
        let path = raw_path.replace('\\', "/");
        if path.starts_with(&reports_prefix) || path.starts_with(&roadmap_prefix) {
            continue;
        }
        offenders.push(path);
    }

    if offenders.is_empty() {
        return Ok(());
    }

    Err(WkasError::Refused(format_l3_refusal(&offenders)).into())
}

/// Maximum number of offending paths included in the L3 refusal
/// diagnostic. Long lists are truncated with a `(... N more)` line so
/// the stderr blob stays readable.
const MAX_REFUSAL_PATHS: usize = 10;

/// Render the L3-gate refusal message for an offending-paths list.
///
/// Format mirrors the leaf spec: one-line header, indented bullet list
/// of paths (up to [`MAX_REFUSAL_PATHS`]), trailing `(... N more)` if
/// truncated, then a pointer at the `committing-changes` skill plus the
/// exemption-set reminder.
///
/// Separated from [`assert_clean_non_artifact_tree`] so tests can pin
/// the wording without rebuilding a libgit2 repo.
fn format_l3_refusal(offenders: &[String]) -> String {
    let mut out = String::new();
    out.push_str(
        "working tree has uncommitted, non-artifact files; commit or remove them before \
         finish-cycle:\n",
    );
    for path in offenders.iter().take(MAX_REFUSAL_PATHS) {
        out.push_str("    ");
        out.push_str(path);
        out.push('\n');
    }
    if offenders.len() > MAX_REFUSAL_PATHS {
        let more = offenders.len() - MAX_REFUSAL_PATHS;
        out.push_str(&format!("    (... {more} more)\n"));
    }
    out.push_str(
        "  Use the `committing-changes` skill (or git add/commit by hand) for the commit \
         messages. Files under __reports__/<slug>/ and __roadmap__/<topic>/ and gitignored \
         paths are exempt from this check",
    );
    out
}

/// Apply outcome + cadence side-effects to `status` in place.
///
/// Mutation rules:
/// - `per-cycle` cadence → `state = NeedsPiReview` regardless of outcome.
/// - `on-milestones` cadence → `state = NeedsPiReview` only when
///   outcome ∈ {Escalated, ProposedResolution, BlockedOnQuestions};
///   otherwise the topic stays in its prior state (typically Active).
/// - `outcome == ProposedResolution` → also set `proposed_resolution: true`.
/// - `outcome == Escalated` → also set `escalation_reason` from args.
fn apply_cadence_and_outcome(status: &mut crate::state::StatusFrontmatter, args: &FinishCycleArgs) {
    let milestone_outcome = matches!(
        args.outcome,
        CycleOutcome::Escalated | CycleOutcome::ProposedResolution | CycleOutcome::BlockedOnQuestions
    );
    match status.review_cadence {
        ReviewCadence::PerCycle => status.state = TopicState::NeedsPiReview,
        ReviewCadence::OnMilestones => {
            if milestone_outcome {
                status.state = TopicState::NeedsPiReview;
            }
            // EXPLICIT: on-milestones + Open outcome leaves the state
            // alone (typically Active). The cycle ended cleanly; no PI
            // review is required until the next milestone outcome.
        }
    }
    if matches!(args.outcome, CycleOutcome::ProposedResolution) {
        status.proposed_resolution = true;
    }
    if matches!(args.outcome, CycleOutcome::Escalated) {
        status.escalation_reason = args.escalation_reason.clone();
    }
}

/// Update the persistent stall counter and return the new value.
///
/// Rules (R01 §"Stall detection"):
/// - Outcome == Open AND signal class is `Ambient` or `None` (no
///   resolution-shaped PI signal observed since begin-cycle) → increment.
/// - Otherwise → reset to zero.
///
/// # Errors
///
/// Returns [`std::io::Error`] from [`crate::state::increment_stall_counter`]
/// or [`crate::state::reset_stall_counter`].
fn update_stall_counter(
    topic: &Topic,
    outcome: CycleOutcome,
    signal: &SignalClass,
) -> std::io::Result<u32> {
    let no_resolution = matches!(signal, SignalClass::Ambient | SignalClass::None);
    if matches!(outcome, CycleOutcome::Open) && no_resolution {
        increment_stall_counter(&topic.root)
    } else {
        reset_stall_counter(&topic.root)?;
        Ok(0)
    }
}

/// Best-effort `dirtree-rdm.sh` roadmap update.
///
/// Routes through [`crate::integration::roadmap::update_roadmap_node`]
/// for each `roadmap_ref` when `<project_root>/__roadmap__/<topic>/
/// README.md` exists (the [`topic_has_roadmap`] gate). Status mapping
/// per the leaf spec (R01 §"Promote to roadmap"):
///
/// | outcome | derived status |
/// |---|---|
/// | [`CycleOutcome::Open`] | (no update — roadmap stays as-is) |
/// | [`CycleOutcome::ProposedResolution`] | `done` |
/// | [`CycleOutcome::BlockedOnQuestions`] | `blocked` |
/// | [`CycleOutcome::Escalated`] | (no update — PI decides) |
///
/// Failures are logged via `eprintln!` and otherwise ignored —
/// finish-cycle is not aborted by roadmap update failures, matching the
/// design plan's "advisory cross-skill side-effect" contract.
fn update_roadmap_best_effort(
    project_root: &Path,
    topic: &str,
    roadmap_refs: &[String],
    outcome: CycleOutcome,
) {
    if roadmap_refs.is_empty() || !topic_has_roadmap(topic, project_root) {
        return;
    }
    let derived_status = match outcome {
        CycleOutcome::ProposedResolution => "done",
        CycleOutcome::BlockedOnQuestions => "blocked",
        // EXPLICIT: Open and Escalated outcomes leave the roadmap node
        // alone. Open is "still in progress"; Escalated hands the
        // question back to the PI, who chooses the new status manually.
        CycleOutcome::Open | CycleOutcome::Escalated => return,
    };
    for r in roadmap_refs {
        if let Err(e) = update_roadmap_node(topic, r, derived_status, project_root) {
            log_roadmap_warning(&e, r, derived_status);
        }
    }
}

/// Print a one-line `warning:` to stderr for a [`RoadmapError`].
///
/// Centralised so all four error variants render with the same prefix,
/// and so [`RoadmapError::ScriptMissing`] (the common "skill not
/// installed" case in CI) reads as informational rather than alarming.
fn log_roadmap_warning(err: &RoadmapError, node: &str, status: &str) {
    match err {
        RoadmapError::ScriptMissing { .. } | RoadmapError::HomeUnset => {
            // Soft-fail: managing-roadmaps not present on this host.
            // The dev-host install path is documented in the leaf spec;
            // CI fixtures do not need it.
            eprintln!(
                "note: skipping roadmap update for `{node}` (`{status}`): {err}"
            );
        }
        RoadmapError::Spawn { .. } | RoadmapError::NonZeroExit { .. } => {
            eprintln!(
                "warning: roadmap update for `{node}` (`{status}`) failed: {err}"
            );
        }
    }
}

/// Commit `chore(<slug>): close cycle-NNN` on the topic branch via libgit2.
///
/// Stages every file under `__threads__/<slug>/cycles/cycle-NNN/` plus
/// the topic's `STATUS.md` (the cadence/stall update) plus any
/// `--artifacts` paths that lie under
/// `<project_root>/__reports__/<slug>/`. Artifact paths outside that
/// prefix produce a stderr warning and are skipped without aborting
/// the cycle (preserves backward compat with agents that pass roadmap
/// leaf paths or other non-report references). Missing artifact paths
/// (file does not exist on disk) are also warned-and-skipped.
///
/// libgit2 commits do not run hooks; this matches the bypass used by
/// [`crate::commands::pi::init`] and tests in temp repos that have no
/// `wkas` on PATH.
///
/// Returns the OID of the new commit so the caller can stamp the
/// lightweight cycle tag on it.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 failure (open, index,
/// signature, tree, commit), I/O failure reading an artifact file
/// from disk for staging, or path-arithmetic failure.
fn commit_close_cycle(
    _repo: &Repository,
    project_root: &Path,
    topic: &Topic,
    cycle_n: u32,
    artifacts: &[String],
) -> Result<git2::Oid> {
    // Stage paths relative to the project root. The repository may have
    // been opened against the main worktree's path, so we re-open at
    // `project_root` to ensure the index points at the right tree.
    let scoped = Repository::open(project_root).with_context(|| {
        format!(
            "failed to re-open repo at `{}` for close-cycle commit",
            project_root.display()
        )
    })?;
    let mut index = scoped
        .index()
        .context("failed to load index for close-cycle commit")?;

    let cycle_rel = Path::new("__threads__")
        .join(&topic.slug)
        .join("cycles")
        .join(crate::cycles::cycle_dir_name(cycle_n));
    for name in crate::cycles::CYCLE_FILES {
        let rel = cycle_rel.join(name);
        index
            .add_path(&rel)
            .with_context(|| format!("failed to stage `{}`", rel.display()))?;
    }
    // Status.md update from the cadence/stall step.
    let status_rel = Path::new("__threads__")
        .join(&topic.slug)
        .join("STATUS.md");
    index
        .add_path(&status_rel)
        .with_context(|| format!("failed to stage `{}`", status_rel.display()))?;

    // Stage `--artifacts` paths under `__reports__/<slug>/`. Foreign
    // paths warn-and-skip; we never abort the cycle for an artifact
    // path issue, because the cycle's audit trail (HANDOFF + WORKLOG)
    // is already on its way to disk.
    let artifact_prefix = Path::new("__reports__").join(&topic.slug);
    for raw in artifacts {
        match resolve_artifact_path(project_root, &artifact_prefix, raw)? {
            ArtifactResolution::Stage { rel, abs } => {
                if !abs.exists() {
                    eprintln!(
                        "wkas finish-cycle: warning: artifact `{}` does not exist on disk; not staged",
                        abs.display()
                    );
                    continue;
                }
                index
                    .add_path(&rel)
                    .with_context(|| format!("failed to stage artifact `{}`", rel.display()))?;
            }
            ArtifactResolution::Skip { reason } => {
                eprintln!("wkas finish-cycle: warning: {reason}; not staged");
            }
        }
    }

    index.write().context("failed to write index")?;
    let tree_oid = index.write_tree().context("failed to write tree")?;
    let tree = scoped
        .find_tree(tree_oid)
        .context("failed to look up tree for close-cycle commit")?;

    let sig = git2::Signature::now("wkas", "wkas@invalid.local")
        .context("failed to build commit signature")?;

    let parent_commit = scoped
        .head()
        .ok()
        .and_then(|h| h.peel_to_commit().ok());
    // BORROW: collect a `Vec<&Commit>` so the libgit2 API can take a
    // slice of borrows; the Vec drops at function exit.
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let summary = format!("close cycle-{cycle_n:03}");
    let message = format_message(CommitType::Chore, &topic.slug, &summary);
    let oid = scoped
        .commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create close-cycle commit")?;
    Ok(oid)
}

/// Resolution outcome for one `--artifacts` path during close-cycle
/// staging.
enum ArtifactResolution {
    /// Path is under `__reports__/<slug>/` and should be staged.
    Stage {
        /// Project-root-relative form (used by `Index::add_path`).
        rel: PathBuf,
        /// Absolute form (used for the on-disk existence probe).
        abs: PathBuf,
    },
    /// Path is outside the artifact prefix; emit a stderr warning and
    /// skip. Recovery is left to the agent who will see the close
    /// commit succeed but the artifact unstaged.
    Skip {
        /// Human-readable diagnostic naming the offending path.
        reason: String,
    },
}

/// Classify an `--artifacts` path against the
/// `<project_root>/__reports__/<slug>/` prefix.
///
/// Inputs may be absolute or project-root-relative. The relative form
/// is preserved verbatim (it is what `Index::add_path` expects);
/// absolute paths are stripped of the `project_root` prefix.
fn resolve_artifact_path(
    project_root: &Path,
    artifact_prefix: &Path,
    raw: &str,
) -> Result<ArtifactResolution> {
    let raw_path = Path::new(raw);
    let (rel, abs) = if raw_path.is_absolute() {
        let stripped = raw_path
            .strip_prefix(project_root)
            .map_err(|_| {
                anyhow!(
                    "artifact path `{raw}` is absolute but not under project root `{}`",
                    project_root.display()
                )
            })?;
        (stripped.to_path_buf(), raw_path.to_path_buf())
    } else {
        (raw_path.to_path_buf(), project_root.join(raw_path))
    };

    if rel.starts_with(artifact_prefix) {
        Ok(ArtifactResolution::Stage { rel, abs })
    } else {
        Ok(ArtifactResolution::Skip {
            reason: format!(
                "artifact path `{}` is outside `{}/`; not committed in close-cycle",
                rel.display(),
                artifact_prefix.display()
            ),
        })
    }
}

/// Handler called from [`crate::commands::llm::finish_cycle`] (the shim).
///
/// Distilled to printing structured output / pretty text. Real work is
/// in [`run_finish_cycle`].
///
/// # Errors
///
/// Propagates errors from [`run_finish_cycle`] verbatim.
#[allow(clippy::too_many_arguments)]
pub fn run_and_print(
    project_root: &Path,
    topic: &str,
    outcome: CycleOutcome,
    next_decision: &str,
    artifacts: &[String],
    roadmap_refs: &[String],
    worklog_file: &Path,
    escalation_reason: Option<&str>,
    no_tag: bool,
    json: bool,
) -> Result<()> {
    let args = FinishCycleArgs {
        topic: topic.to_owned(),
        outcome,
        next_decision: next_decision.to_owned(),
        artifacts: artifacts.to_vec(),
        roadmap_refs: roadmap_refs.to_vec(),
        worklog_file: worklog_file.to_owned(),
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag,
    };
    let out = run_finish_cycle(&args, project_root)?;
    if json {
        let s = serde_json::to_string_pretty(&out)
            .context("failed to serialize finish-cycle output as JSON")?;
        println!("{s}");
    } else {
        println!(
            "✓ finish-cycle: topic=`{topic}` cycle-{cycle:03} outcome={outcome:?} state={state}",
            topic = out.topic,
            cycle = out.cycle,
            outcome = out.outcome,
            state = out.state,
        );
        if out.stalled {
            println!(
                "  ! stall counter reached threshold; topic flipped to stalled"
            );
        }
        println!(
            "  stall counter: {c}, tagged: {t}",
            c = out.stall_counter,
            t = out.tagged
        );
    }
    Ok(())
}
