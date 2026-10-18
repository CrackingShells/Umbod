//! `umbod finish-cycle <topic> ...` — atomic cycle finalization.
//!
//! Step 3 of the cmd-llm-cycle leaf. Runs the design-plan
//! "finish-cycle" sequence end-to-end as one atomic unit guarded by a
//! per-topic flock at `<root>/__threads__/<slug>/.umbod/cycle.lock`:
//!
//! 0. **L3 honesty-contract gate.** Refuse on any untraced
//!    (non-gitignored) file in the working tree, EXCEPT the active
//!    cycle's own `WORKLOG.md` (see [`assert_clean_working_tree`]),
//!    which the agent authors in place and is not required to commit
//!    before finish-cycle. The gate runs after the lock and seal check of
//!    step 1 (which write nothing) and before any other side effect, so
//!    the agent sees the refuse even if the cycle would otherwise succeed.
//! 1. Acquire the per-topic exclusive flock, then classify the cycle with
//!    [`cycle_seal`]. A `Finalized` cycle skips everything below except the
//!    tag and the merge-back ([`complete_finalized_cycle`]); a
//!    `CommittedUnsealed` one is refused; only an `Open` cycle continues.
//! 2. Three inline sub-steps, ordered to close an atomicity gap:
//!    - **2a — validate the STATUS transition** ([`parse_status`] +
//!      [`apply_cadence_and_outcome`], routed through
//!      [`can_transition`]) BEFORE writing any cycle file. Both are
//!      pure reads with no side effects, so an illegal transition now
//!      surfaces as a refusal before the immutable HANDOFF / ARTIFACTS
//!      / WORKLOG triple exists on disk, instead of orphaning it. This
//!      computes — but does not yet persist — the new frontmatter per
//!      the cadence policy:
//!      - `per-cycle` → `state: NeedsPiReview` always;
//!      - `on-milestones` → `state: NeedsPiReview` only when outcome ∈
//!        {Escalated, ProposedResolution, BlockedOnQuestions}.
//!
//!      Outcome side-effects also set `proposed_resolution: true` and
//!      the `escalation_reason` field where applicable.
//!    - **2a½ — unauthored-WORKLOG refusal gate** ([`worklog_is_unauthored`]).
//!      Runs after the transition validation (so an illegal transition
//!      still refuses at the FSM check) and before any cycle file is
//!      written. Refuses when `WORKLOG.md` is still byte-identical to
//!      the begin-cycle template (or empty/whitespace-only) — the agent
//!      must author the cycle's narrative before finish-cycle seals it.
//!    - **2b — write the immutable triple** via [`write_cycle_files`]
//!      (which chmods them read-only). No STATUS mutation is persisted
//!      yet — that is deferred to step 4 so the stall-counter brake can
//!      adjust the state one last time first.
//! 4. Compute the new stall counter ([`classify_signal`] +
//!    [`next_stall_counter`], a pure read). When it reaches
//!    `stall_threshold`, flip `state: Stalled`. The
//!    validated-then-brake-adjusted frontmatter from sub-step 2a and
//!    this step is persisted to disk via [`write_status`] at the tail
//!    of this step. (There is no separate step 3: the former monolithic
//!    "STATUS update" is split into the 2a transition-validation and
//!    this step-4 persistence, sandwiching the 2b file write.) The
//!    counter value is only STAGED ([`stage_stall_counter`], before the
//!    close commit) and persisted by step 8b
//!    ([`apply_staged_stall_counter`], once the cycle is closed), so a
//!    failed-then-retried finish counts the cycle once.
//! 5. Best-effort roadmap update: for each `--roadmap-refs` entry, shell
//!    out to `dirtree-rdm.sh update <ref> done`. Failures are logged but
//!    do not abort finish-cycle.
//! 6. Stamp the cycle's immutability hash via [`store_cycle_hash`] so a
//!    later `umbod validate` can detect post-hoc edits to cycle files.
//! 7. Final commit `chore(<slug>): close cycle-NNN` via libgit2 (which
//!    does not run hooks; consistent with `commands::pi::init`). The
//!    scratch index contains only the immutable cycle-dir triple plus
//!    `STATUS.md`; `--artifacts` paths are recorded into `ARTIFACTS.md`
//!    as the cycle's pointer list but are NOT auto-staged — the L3
//!    gate requires them to be traced before finish-cycle runs.
//! 8. Lightweight tag `cycle/<slug>/NNN` via [`tag_cycle`] unless
//!    `no_tag` is set.
//!    8b. Persist the staged stall counter (see step 4).
//! 9. Drop the flock guard.
//!
//! Working assumption: the PI does not co-edit while a cycle is in
//! flight; drift detection was removed in favour of trust + post-cycle
//! visibility (see `umbod diff`). The begin-cycle snapshot ref is still
//! written and remains load-bearing for `umbod diff`'s after-the-fact
//! reconciliation, but is no longer consulted as a finish-cycle gate.
//!
//! The CLI variant in [`crate::cli::Command::FinishCycle`] carries owned
//! Strings; [`FinishCycleArgs`] mirrors that shape so the dispatch layer
//! can hand its fields directly to [`run_finish_cycle`] without
//! per-call cloning. Inside `run_finish_cycle` we project to the
//! library-side [`crate::cycles::FinishCycleArgs`] (which borrows) for
//! the [`write_cycle_files`] call.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::{Oid, Repository};
use serde::Serialize;

use crate::cli::{CycleOutcome, OutputMode};
use crate::commits::{format_message, CommitType};
use crate::cycles::{
    cycle_dir_path, compute_cycle_dir_hash, cycle_seal, latest_cycle, short_oid, store_cycle_hash,
    validate_handoff, worklog_is_unauthored, write_cycle_files, CycleSeal,
    FinishCycleArgs as LibFinishCycleArgs,
};
use crate::git_ops::{
    branch_checked_out_elsewhere, checkout_branch, cycle_tag_name, merge_no_ff, tag_cycle,
    CheckoutBlock, GitSnapshotLoader, MergeOptions, MergeOutcome,
};
use crate::identity::{agent_signature, AuthorOverride};
use crate::integration::roadmap::{topic_has_roadmap, update_roadmap_node, RoadmapError};
use crate::state::{
    apply_staged_stall_counter, can_transition, classify_signal, parse_status, read_stall_counter,
    stage_stall_counter, write_status, ReviewCadence, SignalClass, TopicState, Trigger,
};
use crate::topics::{load_topic, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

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
    /// Required when `outcome == Escalated`; surfaces in STATUS.
    pub escalation_reason: Option<String>,
    /// Skip the lightweight cycle tag (rare). The cycle is still closed and
    /// merged back; a later `finish-cycle` without this flag creates the
    /// tag at the close commit.
    pub no_tag: bool,
}

/// Structured JSON output of `umbod finish-cycle`.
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
    /// `true` iff the lightweight cycle tag `cycle/<slug>/NNN` exists
    /// after this run (a tag lookup, not an echo of `no_tag`).
    pub tagged: bool,
    /// `true` iff the cycle was already fully finalized before this run
    /// (tag present, merge-back done, nothing left to persist) and this
    /// invocation changed nothing.
    pub already_finalized: bool,
}

/// Run the `umbod finish-cycle` command end-to-end (no author override).
///
/// Back-compat shim for tests: delegates to [`run_finish_cycle_as`] with
/// `author = None` so existing test call sites and struct literals stay
/// unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_finish_cycle_as`].
#[allow(dead_code)]
pub fn run_finish_cycle(args: &FinishCycleArgs, project_root: &Path) -> Result<FinishCycleOutput> {
    run_finish_cycle_as(args, project_root, None)
}

/// Run the `umbod finish-cycle` command end-to-end with an optional author
/// override.
///
/// `author` overrides the commit author for all cycle-path commits (cycle
/// hash ref, close-cycle commit, merge-back commit). When `None`, the
/// identity is resolved from `umbod.agent.*` git config, falling back to
/// the synthetic umbod identity.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `outcome == Escalated` but `escalation_reason` is `None`;
/// - the topic is not present under `__threads__/`;
/// - opening the git repository fails;
/// - resolving the agent commit signature fails (bad git config or
///   `author` override contains an invalid name/email);
/// - no cycle has been opened (begin-cycle was never run);
/// - acquiring the per-topic flock fails (the lock is taken before the
///   cycle is classified);
/// - the cycle is [`CycleSeal::CommittedUnsealed`], or finalized with no
///   close commit — surfaces as [`UmbodError::Refused`];
/// - the L3 honesty-contract gate refuses on an untraced working tree
///   — surfaces as [`UmbodError::Refused`] (`E_REFUSED`, exit 7); see
///   [`assert_clean_working_tree`];
/// - any of the cycle-file writes, STATUS write, immutability-hash
///   store, final commit, or tag-creation steps fails;
/// - the topic→PI-branch merge-back conflicts — surfaces as
///   [`UmbodError::Conflict`] (`E_CONFLICT`, exit 3). The close commit
///   and tag remain on the topic branch.
///
/// # Repeated runs
///
/// A cycle that is already finalized (see [`cycle_seal`]) is never
/// rewritten: a run completes only what the earlier one left undone —
/// the cycle tag, the merge-back — and reports the outcome, state and
/// `tagged` it reads from disk. On a fully finalized cycle it changes
/// nothing and says so ([`FinishCycleOutput::already_finalized`]). See
/// [`complete_finalized_cycle`].
#[allow(clippy::too_many_lines)]
pub fn run_finish_cycle_as(
    args: &FinishCycleArgs,
    project_root: &Path,
    author: Option<&AuthorOverride>,
) -> Result<FinishCycleOutput> {
    if matches!(args.outcome, CycleOutcome::Escalated) && args.escalation_reason.is_none() {
        return Err(UmbodError::Refused(
            "--outcome escalated requires --escalation-reason".to_string(),
        )
        .into());
    }

    let loaded = load_topic(project_root, &args.topic).map_err(UmbodError::from)?;
    let topic = &loaded;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    // -- Preflight: the PI branch must not be held by another worktree -----
    //
    // The merge-back moves the PI branch ref. When another worktree has
    // that branch checked out, the move leaves that worktree's index and
    // files stale (and the realign checkout fails after the cycle is
    // already closed). Refuse here, before any write — a refusal after
    // `write_cycle_files` would leave a half-finished cycle. Covers the
    // completion path below too, which also moves the PI branch.
    let pi_branch = crate::git_ops::working_branch(&repo);
    if let Some(held_at) = branch_checked_out_elsewhere(&repo, &pi_branch)? {
        return Err(UmbodError::Refused(format!(
            "finish-cycle merges `topic/{slug}` into `{pi_branch}`, which is checked out \
             in another worktree at `{path}`",
            slug = topic.slug,
            path = held_at.display(),
        ))
        .into());
    }

    // Resolve the agent identity once — shared across hash, close-commit,
    // and merge-back so all cycle-path commits share the same attribution.
    let sig = agent_signature(&repo, author)
        .with_context(|| "finish-cycle: failed to resolve agent commit signature")?;

    // Resolve the cycle number — must equal the latest on-disk cycle
    // (begin-cycle created it; finish-cycle finalizes the same number).
    let cycle_n = latest_cycle(topic)
        .with_context(|| format!("failed to enumerate cycles for `{}`", args.topic))?
        .ok_or_else(|| {
            UmbodError::NotFound(format!(
                "no cycle directory exists for topic `{}`",
                args.topic
            ))
        })?;

    // -- 1. Per-topic exclusive flock ---------------------------------------
    //
    // Taken BEFORE the cycle is classified: the seal verdict below decides
    // whether this run completes a transaction a previous run started or
    // opens a new one, and two concurrent runs must not both read the same
    // "unfinished" verdict. Every branch below is serialized by this lock.
    let lock_guard = acquire_cycle_lock(topic)?;

    // -- Seal: what does git say about this cycle? -----------------------------
    //
    // The verdict comes from git facts (tag, committed HANDOFF/ARTIFACTS,
    // close commit, hash ref), not from the tag alone: in a clone made
    // without tags a finished cycle has no tag either. It is read before
    // anything that writes — reclaim, `write_cycle_files`, STATUS — so that
    // only an `Open` cycle can ever be rewritten.
    let seal = cycle_seal(topic, &repo, cycle_n)
        .with_context(|| format!("failed to classify cycle-{cycle_n:03} of `{}`", topic.slug))?;
    // EXHAUSTIVE: `Open` is the only variant that falls through to the
    // write path; a finalized cycle is completed (tag + merge-back) and a
    // committed-but-unsealed one is refused.
    match seal {
        CycleSeal::Open => {}
        CycleSeal::Finalized {
            tagged,
            close_commit,
        } => {
            return complete_finalized_cycle(&repo, topic, cycle_n, tagged, close_commit, args, &sig);
        }
        CycleSeal::CommittedUnsealed => {
            return Err(UmbodError::Refused(format!(
                "cycle-{cycle_n:03} of topic `{slug}` has HANDOFF.md and ARTIFACTS.md committed \
                 in HEAD, but no close commit, no tag `{tag}` and no cycle hash ref; \
                 finish-cycle leaves it untouched",
                slug = topic.slug,
                tag = cycle_tag_name(&topic.slug, cycle_n),
            ))
            .into());
        }
    }

    // -- Pre-tag orphan reclaim ----------------------------------------------
    //
    // Second atomicity gap (Bug #2): `write_cycle_files` chmods the
    // HANDOFF/ARTIFACTS/WORKLOG triple read-only, but nothing between
    // that write and the close-commit + tag step is crash-safe. A run
    // that reaches `write_cycle_files` and then crashes (or refuses,
    // e.g. on an illegal transition surfaced by a later cycle-N retry)
    // leaves a "pre-tag orphan": the cycle-dir files exist and are
    // read-only, but no close commit was ever made. Left alone, this
    // poisons every retry — the L3 gate below refuses on the now-untraced
    // files, and their read-only bits block a plain overwrite.
    //
    // Reached only for an `Open` cycle (the seal match above returned for
    // every other verdict), so reclaim can never touch a cycle whose
    // HANDOFF/ARTIFACTS are committed.
    if pre_tag_orphan_engaged(&repo, topic, cycle_n)? {
        reclaim_pre_tag_orphan(&repo, topic, cycle_n)
            .with_context(|| format!("failed to reclaim pre-tag orphan for cycle {cycle_n:03}"))?;
    }

    // -- L3 gate: refuse on any untraced (non-gitignored) working-tree state
    //
    // The honesty contract requires every artifact to trace to a commit
    // hash. Before doing any work, enumerate the working tree and refuse
    // if any uncommitted, non-gitignored file exists. Only gitignored
    // paths and the ACTIVE cycle's own `WORKLOG.md` are exempt; every
    // other path the agent (or its sub-agents) produced must be
    // committed before finish-cycle. How to commit is the agent's
    // concern — the CLI states the requirement, not the mechanism.
    //
    // The WORKLOG exemption exists because `begin-cycle` commits a
    // writable in-place template and the agent then edits it in place
    // over the course of the cycle; `write_cycle_files` seals those
    // edits without ever requiring them to be committed first (the
    // close commit at step 7 is what commits the sealed bytes). Without
    // this exemption an authored-but-uncommitted WORKLOG would always
    // trip the L3 gate, which would defeat the whole in-place-authoring
    // design. The exempt path is matched as a full relative-path string
    // (never a suffix/prefix), so another topic's or a stale cycle's
    // WORKLOG is never accidentally exempted.
    let active_worklog_rel = format!(
        "__threads__/{slug}/cycles/{cyc}/WORKLOG.md",
        slug = topic.slug,
        cyc = crate::cycles::cycle_dir_name(cycle_n),
    );
    assert_clean_working_tree(&repo, Some(active_worklog_rel.as_str()))?;

    // -- 2a. Validate the STATUS transition BEFORE writing any cycle file --
    //
    // `parse_status` + `apply_cadence_and_outcome` are pure reads plus
    // the `can_transition` FSM check — no side effects. Hoisting them
    // ahead of `write_cycle_files` closes the atomicity gap that let an
    // illegal transition orphan the immutable HANDOFF/ARTIFACTS/WORKLOG
    // triple: if the transition is illegal we now return before any
    // file is written, so a retry never has to fight read-only leftovers.
    let (status, body) = parse_status(&topic.status_path)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to parse STATUS.md for topic `{}`", topic.slug))?;
    let mut new_status = status;
    apply_cadence_and_outcome(&mut new_status, args)?;

    // -- Unauthored-WORKLOG refusal gate --------------------------------
    //
    // Runs AFTER the STATUS-transition validation above (so an illegal
    // transition still refuses at the FSM check, preserving
    // `finish_cycle_illegal_transition_writes_no_files`) and BEFORE
    // `write_cycle_files` (so a refusal here leaves no HANDOFF/ARTIFACTS
    // behind either). `begin-cycle` plants a writable WORKLOG.md
    // template in every fresh cycle dir; if the agent never touched it
    // this cycle (still byte-identical to the template, or
    // empty/whitespace-only), finish-cycle refuses rather than sealing
    // an empty narrative. This is a pure read plus a byte comparison —
    // no side effects — so the refusal is cheap and leaves the tree
    // exactly as the agent left it.
    let active_worklog_path = cycle_dir_path(topic, cycle_n).join("WORKLOG.md");
    let active_worklog_bytes = fs::read(&active_worklog_path).with_context(|| {
        format!(
            "failed to read WORKLOG.md at `{}` for the unauthored-WORKLOG gate",
            active_worklog_path.display()
        )
    })?;
    if worklog_is_unauthored(&active_worklog_bytes, &topic.slug, cycle_n) {
        return Err(UmbodError::Refused(format!(
            "WORKLOG.md at `{}` is unauthored (still the begin-cycle template, or empty); \
             author this cycle's narrative in place before running finish-cycle",
            active_worklog_path.display()
        ))
        .into());
    }

    // -- 2b. Write HANDOFF / ARTIFACTS / WORKLOG -----------------------------
    //
    // Working assumption: the PI does not co-edit while a cycle is in
    // flight, so no drift gate is applied here. The begin-cycle
    // snapshot ref is still written (load-bearing for `umbod diff`); it
    // is simply no longer consulted as a finish-cycle pre-condition.
    let loader = GitSnapshotLoader::new(&repo);

    let lib_args = LibFinishCycleArgs {
        next_decision: args.next_decision.as_str(),
        artifacts: args.artifacts.as_slice(),
        roadmap_refs: args.roadmap_refs.as_slice(),
        outcome: args.outcome,
    };
    write_cycle_files(topic, cycle_n, lib_args)
        .with_context(|| format!("failed to write cycle files for cycle {cycle_n:03}"))?;

    // -- 4. Stall counter ---------------------------------------------------
    let signal = classify_signal(&topic.root, &topic.slug, &loader)
        .with_context(|| format!("failed to classify PI signal for `{}`", args.topic))?;
    // Computed here, persisted only once the cycle is closed (step 8b):
    // a close commit that fails and is retried must not count twice.
    let counter_now = next_stall_counter(&topic.root, args.outcome, &signal).with_context(|| {
        format!(
            "failed to read stall counter at `{}`",
            topic.root.join(".umbod").join("counter").display()
        )
    })?;
    let stalled = if matches!(new_status.state, TopicState::Stalled) {
        true
    } else if counter_now >= new_status.stall_threshold && counter_now > 0 {
        // Route the stall flip through the FSM table too: the post-cadence
        // state is `NeedsPiReview` (per-cycle) or `Active` (on-milestones +
        // Open), both of which have a `StallThresholdReached → Stalled` edge.
        new_status.state = can_transition(new_status.state, Trigger::StallThresholdReached)
            .with_context(|| {
                format!(
                    "finish-cycle: cannot apply stall brake from state `{}`",
                    new_status.state
                )
            })?;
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
    store_cycle_hash(&repo, &topic.slug, cycle_n, &hash, &sig)
        .with_context(|| format!("failed to store cycle hash for cycle {cycle_n:03}"))?;

    // -- 6b. Stage the counter ----------------------------------------------
    //
    // The value is staged (not applied) before the close commit so that a
    // run that dies between the close commit and step 8b leaves it on disk
    // for the completion run to persist (`complete_finalized_cycle`).
    // Staging again on a retry of an unclosed cycle overwrites it with the
    // value computed from the still-unchanged counter file.
    stage_stall_counter(&topic.root, cycle_n, counter_now).with_context(|| {
        format!(
            "failed to stage stall counter under `{}`",
            topic.root.join(".umbod").display()
        )
    })?;

    // -- 7. Final commit `chore(<slug>): close cycle-NNN` -------------------
    let commit_oid =
        commit_close_cycle(&repo, project_root, topic, cycle_n, args.roadmap_refs.as_slice(), &sig)
            .with_context(|| format!("failed to commit close of cycle {cycle_n:03}"))?;

    // -- 8. Lightweight tag `cycle/<slug>/NNN` ------------------------------
    if !args.no_tag {
        tag_cycle(&repo, &topic.slug, cycle_n, commit_oid)
            .with_context(|| format!("failed to tag cycle {cycle_n:03}"))?;
    }

    // -- 8b. Persist the counter --------------------------------------------
    //
    // The cycle is now closed (close commit, and the tag unless `--no-tag`),
    // so it is counted: exactly once per closed cycle. A failure before
    // this point leaves the counter file untouched.
    apply_staged_stall_counter(&topic.root, cycle_n)
        .with_context(|| format!("failed to persist stall counter for cycle {cycle_n:03}"))?;

    // -- 9. Cycle-boundary merge-back: topic → PI branch --------------------
    //
    // Symmetric counterpart to `begin-cycle`'s PI-branch → topic sync.
    // After the close commit + tag are on the topic branch, fold the
    // cycle back into the PI working branch so every closed cycle (Open,
    // ProposedResolution, BlockedOnQuestions, Escalated) becomes visible
    // there as one inspectable merge.
    //
    // `ff_when_possible: false` because we want a merge commit on the PI
    // branch regardless of topology — the merge is the cycle-boundary
    // signal the PI inspects in that branch's log.
    //
    // Conflict → return `UmbodError::Conflict`. The close commit + tag
    // remain on topic; a later `finish-cycle` finds the cycle finalized
    // (see the seal match above) and retries only the merge-back.
    merge_back_to_pi_branch_or_refuse(&repo, &topic.slug, cycle_n, commit_oid, &sig)?;

    // -- 10. Drop flock guard -----------------------------------------------
    drop(lock_guard);

    Ok(FinishCycleOutput {
        topic: topic.slug.clone(),
        cycle: cycle_n,
        outcome: args.outcome,
        state: new_status.state,
        stall_counter: counter_now,
        stalled,
        tagged: cycle_tag_exists(&repo, &topic.slug, cycle_n),
        already_finalized: false,
    })
}

/// Return `true` when the lightweight tag `cycle/<slug>/NNN` exists.
fn cycle_tag_exists(repo: &Repository, slug: &str, cycle: u32) -> bool {
    repo.find_reference(&format!("refs/tags/{}", cycle_tag_name(slug, cycle)))
        .is_ok()
}

/// The kebab-case label of a cycle outcome, as HANDOFF.md spells it.
fn outcome_label(outcome: CycleOutcome) -> &'static str {
    // EXHAUSTIVE: every outcome has a HANDOFF.md spelling.
    match outcome {
        CycleOutcome::Open => "open",
        CycleOutcome::ProposedResolution => "proposed-resolution",
        CycleOutcome::BlockedOnQuestions => "blocked-on-questions",
        CycleOutcome::Escalated => "escalated",
    }
}

/// Complete the transaction of a cycle that `finish-cycle` already closed.
///
/// Reached from [`run_finish_cycle_as`] under the cycle lock when
/// [`cycle_seal`] says the cycle is [`CycleSeal::Finalized`]: its
/// HANDOFF/ARTIFACTS are committed in a close commit (tagged or not).
/// Whatever stopped the earlier run — a failed tag step, a merge-back
/// conflict the PI has since resolved — this finishes only what is
/// missing, in the order the first run would have:
///
/// 1. create `cycle/<slug>/NNN` at the close commit (skipped with
///    `--no-tag`, or when the tag already exists);
/// 2. merge the close commit into the PI branch (a no-op when the PI
///    branch already contains it).
///
/// It never calls `write_cycle_files`, never reclaims, never touches
/// STATUS.md: the cycle's files are sealed history. The outcome, state,
/// stall counter and `tagged` it reports are read from HANDOFF.md,
/// STATUS.md, the counter file and the tag lookup — the arguments of
/// this invocation (`--outcome`, `--next-decision`, ...) describe the
/// cycle only while it is being closed, and are ignored here.
///
/// STATUS.md and the counter are read BEFORE the merge-back: the
/// merge-back realigns HEAD (and the working tree) onto the PI branch on
/// success, whose STATUS.md copy need not carry the closed cycle's
/// update (a PI conflict resolution is hand-written).
///
/// # Errors
///
/// - [`UmbodError::Refused`] when the verdict is `Finalized` but no close
///   commit was found (only a hash ref or a dangling tag vouches for it);
/// - [`UmbodError::Conflict`] when the merge-back conflicts;
/// - [`anyhow::Error`] for an unreadable HANDOFF.md / STATUS.md, a failed
///   tag creation, or a libgit2 failure.
fn complete_finalized_cycle(
    repo: &Repository,
    topic: &Topic,
    cycle_n: u32,
    tagged: bool,
    close_commit: Option<Oid>,
    args: &FinishCycleArgs,
    sig: &git2::Signature<'_>,
) -> Result<FinishCycleOutput> {
    let tag = cycle_tag_name(&topic.slug, cycle_n);
    let Some(close) = close_commit else {
        let why = if tagged {
            format!("tag `{tag}` exists but does not point at a commit")
        } else {
            format!(
                "its cycle hash ref exists, no close commit `chore({slug}): close cycle-{cycle_n:03}` \
                 is reachable from HEAD, and tag `{tag}` is absent",
                slug = topic.slug
            )
        };
        return Err(UmbodError::Refused(format!(
            "cycle-{cycle_n:03} of topic `{slug}` is finalized, but {why}; \
             finish-cycle leaves it untouched",
            slug = topic.slug
        ))
        .into());
    };

    // The sealed files must be on disk: they are what the outcome is read
    // from, and completion never writes them. A finalized cycle whose
    // directory was deleted from the working tree is refused, untouched.
    let cycle_dir = cycle_dir_path(topic, cycle_n);
    let absent: Vec<&str> = crate::cycles::FINISH_SYNTHESIZED_FILES
        .iter()
        .copied()
        .filter(|name| !cycle_dir.join(name).is_file())
        .collect();
    if !absent.is_empty() {
        return Err(UmbodError::Refused(format!(
            "cycle-{cycle_n:03} of topic `{slug}` is finalized (close commit {close}; tag `{tag}` \
             {tag_state}), but {files} {verb} absent from `{dir}`; finish-cycle writes nothing",
            slug = topic.slug,
            tag_state = if tagged { "exists" } else { "is absent" },
            files = absent.join(" and "),
            verb = if absent.len() == 1 { "is" } else { "are" },
            dir = cycle_dir.display(),
        ))
        .into());
    }

    // Values that describe the closed cycle, from disk.
    let handoff_path = cycle_dir_path(topic, cycle_n).join("HANDOFF.md");
    let handoff = validate_handoff(&handoff_path)
        .with_context(|| format!("failed to read HANDOFF.md at `{}`", handoff_path.display()))?;
    let (status, _) = parse_status(&topic.status_path)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to re-read STATUS.md for topic `{}`", topic.slug))?;
    if args.outcome != handoff.outcome {
        eprintln!(
            "umbod: finish-cycle: cycle-{cycle_n:03} of `{slug}` is already closed with outcome \
             `{recorded}` (HANDOFF.md); `--outcome {given}` is not applied",
            slug = topic.slug,
            recorded = outcome_label(handoff.outcome),
            given = outcome_label(args.outcome),
        );
    }

    let tag_created = if tagged || args.no_tag {
        false
    } else {
        tag_cycle(repo, &topic.slug, cycle_n, close)
            .with_context(|| format!("failed to tag cycle {cycle_n:03}"))?;
        eprintln!(
            "umbod: finish-cycle: created tag `{tag}` at close commit {}",
            short_oid(close)
        );
        true
    };

    // The counter rule: a finish stages the counter value before the close
    // commit and persists it right after the tag (after the close commit
    // with `--no-tag`). A staged value for this cycle that is still on disk
    // therefore means the first run died between those steps and the cycle
    // was never counted; persisting it now counts it once. Nothing staged
    // means it was already persisted (or the cycle predates staging).
    let counted = apply_staged_stall_counter(&topic.root, cycle_n)
        .with_context(|| format!("failed to persist stall counter for cycle {cycle_n:03}"))?
        .is_some();
    let stall_counter = read_stall_counter(&topic.root).unwrap_or(0);

    let merge = merge_back_to_pi_branch_or_refuse(repo, &topic.slug, cycle_n, close, sig)?;
    // EXHAUSTIVE: the run changed nothing only when the tag already
    // existed (or was not requested), no counter was persisted and the
    // merge-back had nothing to do.
    let already_finalized = match merge {
        MergeBack::AlreadyMerged => !tag_created && !counted,
        MergeBack::Merged => false,
    };
    Ok(FinishCycleOutput {
        topic: topic.slug.clone(),
        cycle: cycle_n,
        outcome: handoff.outcome,
        state: status.state,
        stall_counter,
        stalled: matches!(status.state, TopicState::Stalled),
        tagged: cycle_tag_exists(repo, &topic.slug, cycle_n),
        already_finalized,
    })
}

/// Return `true` when cycle `cycle_n` of `topic` shows the crash
/// artifact of a run that started its write path but never made the
/// close commit: `HANDOFF.md` or `ARTIFACTS.md` exists in the cycle
/// directory or has an index entry, or the STATUS writer's temp file
/// `.STATUS.md.tmp` is left in the topic directory.
///
/// Only meaningful for a cycle [`cycle_seal`] classified as
/// [`CycleSeal::Open`] (the caller's contract): for a finalized cycle
/// those same files are committed history, not orphans.
///
/// Deliberately narrower than "any of [`crate::cycles::CYCLE_FILES`]
/// exists": `begin-cycle` now plants a writable WORKLOG.md template in
/// every fresh cycle dir (see
/// [`crate::cycles::render_worklog_template`]), so a cycle dir with only
/// `WORKLOG.md` on disk is the normal in-progress-cycle state, not a
/// crash artifact. `write_cycle_files` always writes `HANDOFF.md` before
/// `ARTIFACTS.md` before `WORKLOG.md`, so a genuine pre-tag orphan (a
/// crash mid-`write_cycle_files`) always leaves at least `HANDOFF.md` on
/// disk — checking `HANDOFF.md`/`ARTIFACTS.md` alone still catches every
/// real orphan while no longer misfiring on the begin-cycle template.
///
/// # Errors
///
/// Propagates [`anyhow::Error`] from reading the index.
fn pre_tag_orphan_engaged(repo: &Repository, topic: &Topic, cycle_n: u32) -> Result<bool> {
    let cycle_dir = cycle_dir_path(topic, cycle_n);
    if crate::cycles::FINISH_SYNTHESIZED_FILES
        .iter()
        .any(|name| cycle_dir.join(name).exists())
        || status_tmp_path(topic).exists()
    {
        return Ok(true);
    }
    let index = repo.index().context("failed to read the git index")?;
    Ok(crate::cycles::FINISH_SYNTHESIZED_FILES.iter().any(|name| {
        crate::cycles::cycle_rel_path(topic, repo, cycle_n, name)
            .is_some_and(|rel| index.get_path(&rel, 0).is_some())
    }))
}

/// The temp file `state::write_status` leaves beside STATUS.md when it
/// is killed between creating it and renaming it into place.
fn status_tmp_path(topic: &Topic) -> std::path::PathBuf {
    topic
        .status_path
        .with_file_name(".STATUS.md.tmp")
}

/// Reclaim a pre-tag orphan cycle dir so `finish-cycle` can retry
/// cleanly.
///
/// Independent crash artifacts are cleaned up here:
///
/// 1. **Untracked `HANDOFF.md` / `ARTIFACTS.md`.**
///    [`crate::cycles::FINISH_SYNTHESIZED_FILES`] are only ever written
///    by `write_cycle_files` and only ever committed by the
///    close-commit that stamps the cycle tag — so a copy on disk that
///    HEAD's tree does not contain is an untracked crash artifact. For
///    each such file: relax its read-only bit, unlink it, and log the
///    removal (no silent deletion — the agent should know a stale
///    artifact was cleared). A file whose blob IS in HEAD's tree is
///    committed history (e.g. a finalized cycle whose tag is absent in
///    this clone) and is never unlinked; it is left in place and logged.
///    The cycle directory itself is kept (mirrors
///    [`create_cycle_dir`][cd]'s contract that the dir pre-exists for
///    [`write_cycle_files`]).
/// 2. **`WORKLOG.md` is NEVER deleted or restored.** Unlike HANDOFF /
///    ARTIFACTS, `WORKLOG.md` is authored by the agent in place over
///    the course of the cycle; `write_cycle_files` only verifies it
///    exists and chmods it read-only — it never rewrites the bytes. On
///    a crash between that seal and the close commit, the on-disk
///    WORKLOG.md IS the agent's authored work. A prior version of this
///    function restored it from HEAD's committed template (or unlinked
///    it when no committed blob existed) — that is a data-loss bug: it
///    would silently discard everything the agent wrote this cycle on
///    every retry. The fix: reclaim only relaxes WORKLOG's read-only
///    bit, so the retry's `write_cycle_files` can re-verify and re-seal
///    the exact same bytes. Nothing about WORKLOG is ever unlinked or
///    checked out from HEAD here.
/// 3. **Uncommitted STATUS.md.** If the working-tree `STATUS.md`
///    differs from HEAD's committed copy, force a path-scoped
///    `checkout_head` restoring only `__threads__/<slug>/STATUS.md` to
///    HEAD's version. This is the sole justification for touching
///    STATUS here: a crashed run may have written the cadence/outcome
///    STATUS mutation to disk without committing it, which would
///    otherwise trip the L3 gate on a file this same function is
///    trying to make retry-safe. The checkout is deliberately
///    path-scoped (never whole-tree) and skipped entirely when the
///    contents already match, so a clean STATUS.md is left untouched.
///
/// [cd]: crate::cycles::create_cycle_dir
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any I/O failure relaxing permissions
/// or unlinking a cycle file, or any libgit2 failure reading HEAD's
/// committed blobs or performing the scoped STATUS.md checkout.
fn reclaim_pre_tag_orphan(repo: &Repository, topic: &Topic, cycle_n: u32) -> Result<()> {
    let cycle_dir = cycle_dir_path(topic, cycle_n);

    // Index entries of the paths unlinked below, removed with them: a run
    // killed while staging the close commit leaves `HANDOFF.md` /
    // `ARTIFACTS.md` added to the index, and an entry whose file is gone
    // would trip the L3 gate just like the file did.
    let mut index = repo.index().context("failed to read the git index for reclaim")?;
    index
        .read(true)
        .context("failed to refresh the git index for reclaim")?;
    let mut index_changed = false;

    for name in crate::cycles::FINISH_SYNTHESIZED_FILES {
        let path = cycle_dir.join(name);
        // A file whose blob is in HEAD's tree is committed history, not a
        // crash artifact: leave it alone. Unlinking it would delete a
        // finalized cycle's record from the working tree (a clone made
        // without tags reaches this point for a finished cycle).
        let rel = crate::cycles::cycle_rel_path(topic, repo, cycle_n, name).ok_or_else(|| {
            anyhow!(
                "cannot place `{}` under the repository workdir; \
                 not unlinking it without knowing whether HEAD tracks it",
                path.display()
            )
        })?;
        let tracked = crate::cycles::read_head_blob(repo, &rel)
            .with_context(|| format!("failed to look up `{}` in HEAD's tree", rel.display()))?
            .is_some();
        if tracked {
            if path.exists() {
                eprintln!(
                    "umbod: finish-cycle: `{}` is committed in HEAD; left in place",
                    path.display()
                );
            }
            continue;
        }
        if index.get_path(&rel, 0).is_some() {
            index
                .remove_path(&rel)
                .with_context(|| format!("failed to unstage `{}`", rel.display()))?;
            index_changed = true;
            eprintln!(
                "umbod: finish-cycle: reclaimed pre-tag orphan — unstaged `{}`",
                rel.display()
            );
        }
        if !path.exists() {
            continue;
        }
        relax_readonly_file(&path)
            .with_context(|| format!("failed to relax read-only bit on `{}`", path.display()))?;
        fs::remove_file(&path)
            .with_context(|| format!("failed to remove stale cycle file `{}`", path.display()))?;
        eprintln!(
            "umbod: finish-cycle: reclaimed pre-tag orphan — removed stale `{}`",
            path.display()
        );
    }
    if index_changed {
        index.write().context("failed to write the git index after reclaim")?;
    }

    // The STATUS writer's own temp file, when a run was killed mid-write.
    // Removed only when HEAD does not track it.
    let status_tmp = status_tmp_path(topic);
    if status_tmp.exists() {
        let tmp_rel = format!("__threads__/{}/.STATUS.md.tmp", topic.slug);
        let tracked = crate::cycles::read_head_blob(repo, Path::new(&tmp_rel))
            .with_context(|| format!("failed to look up `{tmp_rel}` in HEAD's tree"))?
            .is_some();
        if !tracked {
            fs::remove_file(&status_tmp).with_context(|| {
                format!("failed to remove stale `{}`", status_tmp.display())
            })?;
            eprintln!(
                "umbod: finish-cycle: reclaimed pre-tag orphan — removed stale `{}`",
                status_tmp.display()
            );
        }
    }

    // WORKLOG.md is never unlinked or restored: it is authored by the
    // agent in place and only sealed (chmod 0o444, bytes untouched) by
    // `write_cycle_files`. Relaxing the read-only bit is the entire
    // extent of reclaim's WORKLOG handling — see point 2 above.
    let worklog_path = cycle_dir.join("WORKLOG.md");
    if worklog_path.exists() {
        relax_readonly_file(&worklog_path).with_context(|| {
            format!("failed to relax read-only bit on `{}`", worklog_path.display())
        })?;
    }

    let status_rel = format!("__threads__/{}/STATUS.md", topic.slug);
    let head_status_bytes = crate::cycles::read_head_blob(repo, Path::new(&status_rel))
        .with_context(|| format!("failed to read `{status_rel}` at HEAD for pre-tag orphan reclaim"))?;
    let working_status_bytes = fs::read(&topic.status_path).with_context(|| {
        format!(
            "failed to read working-tree STATUS.md at `{}`",
            topic.status_path.display()
        )
    })?;
    if head_status_bytes.as_deref() != Some(working_status_bytes.as_slice()) {
        let mut co = git2::build::CheckoutBuilder::new();
        co.path(&status_rel);
        co.force();
        repo.checkout_head(Some(&mut co)).with_context(|| {
            format!("failed to restore `{status_rel}` from HEAD during pre-tag orphan reclaim")
        })?;
    }
    Ok(())
}

/// Clear the read-only bit on a single regular file.
///
/// Narrower than [`crate::commands::llm::begin_cycle`]'s private
/// directory-recursive `relax_readonly` helper (not visible
/// cross-module): the reclaim path here only ever unlinks the three
/// known [`crate::cycles::CYCLE_FILES`] names, never a whole directory
/// tree.
///
/// # Errors
///
/// Returns [`std::io::Error`] when reading the file's current
/// permissions via [`fs::metadata`] or re-applying the relaxed
/// permissions via [`fs::set_permissions`] fails (e.g. the file
/// vanished between the caller's existence check and this call, or the
/// process lacks permission to chmod it).
fn relax_readonly_file(path: &Path) -> std::io::Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(path, perms)
}

/// What the merge-back did to the PI branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeBack {
    /// The PI branch moved: a merge commit (or fast-forward) was made.
    Merged,
    /// The PI branch already contained the close commit; nothing moved.
    AlreadyMerged,
}

/// Call [`merge_no_ff`] with close-commit → PI-branch discipline and
/// map outcomes to the finish-cycle UX.
///
/// `close` is the cycle's close commit. It is merged by OID rather than
/// through the `topic/<slug>` ref: the two coincide while the cycle is
/// being closed, and a completion run (tagless clone, ref deleted) must
/// not depend on that branch existing.
///
/// Successful merges (FF — impossible here since `ff_when_possible`
/// is false, MergeCommitMade, NoOp) emit a one-line stderr advisory,
/// realign HEAD onto the PI branch (see [`realign_head_to_pi_branch`]),
/// then return which of [`MergeBack`] happened. Conflicts wrap a
/// [`UmbodError::Conflict`] diagnostic naming the offending paths.
///
/// `sig` is forwarded to [`merge_no_ff`] as both the author and
/// committer on any merge commit produced.
///
/// # Errors
///
/// - [`UmbodError::Conflict`] (`E_CONFLICT == 3`) when the merge
///   conflicts;
/// - [`anyhow::Error`] for any libgit2 failure walking the refs.
fn merge_back_to_pi_branch_or_refuse(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    close: Oid,
    sig: &git2::Signature<'_>,
) -> Result<MergeBack> {
    // Resolve the configured PI branch once — used as the merge TARGET
    // and in every advisory/diagnostic below.
    let branch = crate::git_ops::working_branch(repo);
    let topic_branch = format!("topic/{slug}");
    let template = format!("Merge {topic_branch} into {branch} (close cycle-{cycle:03})");
    match merge_no_ff(
        repo,
        &close.to_string(),
        &branch,
        MergeOptions {
            ff_when_possible: false,
            commit_message_template: Some(template),
        },
        sig,
    )
    .with_context(|| format!("finish-cycle: failed to merge `{topic_branch}` into `{branch}`"))?
    {
        Ok(MergeOutcome::FastForwarded) => {
            // UNREACHABLE in practice: `ff_when_possible: false` forces
            // a merge commit. We log defensively so a future relaxation
            // surfaces in stderr rather than going unnoticed.
            eprintln!(
                "umbod: finish-cycle: fast-forwarded `{branch}` to `{topic_branch}` \
                 (unexpected — ff was not requested)"
            );
            realign_head_to_pi_branch(repo, &branch, &topic_branch);
            Ok(MergeBack::Merged)
        }
        Ok(MergeOutcome::MergeCommitMade { oid }) => {
            eprintln!(
                "umbod: finish-cycle: merged `{topic_branch}` into `{branch}` ({oid})"
            );
            realign_head_to_pi_branch(repo, &branch, &topic_branch);
            Ok(MergeBack::Merged)
        }
        Ok(MergeOutcome::NoOp) => {
            // The PI branch is already a descendant of topic — typical
            // only when the close commit produced no new content (a rare
            // shape with `--no-tag` retries). Silent continuation on the
            // merge advisory itself, but the realignment below still
            // matters: `merge_no_ff` treats NoOp as "nothing to do" and
            // never touches HEAD, yet NoOp here means the PI branch
            // already carries this cycle while HEAD may still be sat on
            // `topic_branch` — the same misalignment as the other two
            // arms.
            realign_head_to_pi_branch(repo, &branch, &topic_branch);
            Ok(MergeBack::AlreadyMerged)
        }
        Err(conflict) => {
            let paths_joined = conflict
                .paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            // Both sides of the conflict, as OIDs: the close commit being
            // merged and the PI branch tip it was merged into.
            let tip = repo
                .find_reference(&format!("refs/heads/{branch}"))
                .ok()
                .and_then(|r| r.peel_to_commit().ok())
                .map_or_else(|| "unresolvable".to_owned(), |c| c.id().to_string());
            Err(UmbodError::Conflict(format!(
                "finish-cycle: merge of close commit {close} (`{topic_branch}`) into \
                 `{branch}` at {tip} conflicts on {paths_joined}; the close commit stays \
                 on `{topic_branch}`"
            ))
            .into())
        }
    }
}

/// Best-effort HEAD realignment after a successful merge-back.
///
/// `merge_no_ff`'s doc comment states that it only refreshes HEAD when
/// HEAD was already on `branch` before the merge, and that "when HEAD is
/// elsewhere the caller is responsible for re-aligning." Nothing
/// discharged that responsibility until now: `finish-cycle` normally runs
/// with HEAD on `topic/<slug>` (begin-cycle checked it out and nothing
/// checks the PI branch back out in between), so after every closed
/// cycle `branch` had advanced underneath HEAD while HEAD stayed on
/// `topic/<slug>` — tripping `assert_head_on_working_branch` on the very
/// next PI-side command. This helper is that missing re-alignment,
/// called from all three success arms of the merge-back match above
/// (`FastForwarded`, `MergeCommitMade`, and `NoOp` — see the comment on
/// the `NoOp` arm for why it needs realigning too).
///
/// Deliberately infallible from the caller's point of view: by the time
/// this runs, the close commit, the tag, and the merge commit have all
/// already landed on disk — the cycle IS complete regardless of what
/// happens here. Turning a blocked or failed checkout into an `Err`
/// would report a finished cycle as failed and would make finish-cycle's
/// exit code depend on unrelated worktree state (a dirty tracked file
/// having nothing to do with the cycle just finished). This mirrors the
/// existing best-effort postures elsewhere in this module —
/// `update_roadmap_best_effort`'s `dirtree-rdm` invocation and
/// `stage_roadmap_ref_mutations`'s foreign-prefix-ref warning both warn
/// and continue rather than fail the whole command. A blocked or failed
/// checkout here is logged as one `umbod: warning:` line stating where
/// HEAD is, which branch it was expected on, that the cycle is complete
/// on `branch` regardless, and the reason — then execution continues.
fn realign_head_to_pi_branch(repo: &Repository, branch: &str, topic_branch: &str) {
    // Best-effort read of HEAD's position before the checkout attempt, so
    // the success advisory can tell "HEAD moved" apart from "HEAD was
    // already there" — `checkout_branch` no-ops silently in the latter
    // case. A failed read just falls through to the checkout attempt
    // below (reported as "realigned"); this helper stays infallible, so
    // no error path is added here.
    let already_on_branch = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_owned))
        .is_some_and(|current| current == branch);

    // EXHAUSTIVE: every `CheckoutBlock` variant must be worded as a warning
    // reason; a new variant is a new way for the realign to be blocked.
    let reason = match checkout_branch(repo, branch) {
        Ok(Ok(())) => {
            if already_on_branch {
                eprintln!("umbod: finish-cycle: HEAD is already on `{branch}`");
            } else {
                eprintln!("umbod: finish-cycle: HEAD realigned to `{branch}`");
            }
            return;
        }
        Ok(Err(CheckoutBlock::DirtyTree)) => {
            "the working tree has uncommitted tracked changes".to_owned()
        }
        Ok(Err(CheckoutBlock::BranchMissing)) => {
            format!("`{branch}` does not exist as a local branch (unexpected)")
        }
        Ok(Err(CheckoutBlock::CheckedOutElsewhere { path })) => {
            format!("`{branch}` is checked out in another worktree at `{}`", path.display())
        }
        Err(err) => format!("realigning failed ({err})"),
    };
    // The HEAD *ref* is still on `topic_branch` on every path into this
    // warning: `checkout_branch` gates both `CheckoutBlock` variants
    // before calling `set_head`, and a genuine libgit2 failure surfaces
    // in the outer `Err` before or at `set_head` too. The one exception is
    // the working tree, not the ref: `checkout_branch` calls
    // `checkout_tree` (which can mutate files on disk) before `set_head`
    // (which moves the ref), so an outer `Err` from `set_head` itself
    // means the files already match `branch` even though `HEAD` — and
    // this diagnostic — still name `topic_branch`.
    // Report where HEAD actually is now; fall back to the branch it was
    // on before the attempt when it cannot be read.
    let head_now = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_owned))
        .unwrap_or_else(|| topic_branch.to_owned());
    eprintln!(
        "umbod: warning: finish-cycle: HEAD is on `{head_now}`, expected `{branch}`; the \
         cycle is complete on `{branch}`; {reason}"
    );
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Acquire an exclusive `flock` on `<topic.root>/.umbod/cycle.lock`.
///
/// Thin wrapper over [`crate::cycles::try_lock_cycle`] (shared with
/// `abort-cycle` and `begin-cycle --abort-prior`) that keeps this
/// command's refusal text. The guard's `Drop` releases the lock.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any open / lock failure (most often
/// "another process holds the lock"; the design treats this as a refuse
/// rather than block-and-retry).
fn acquire_cycle_lock(topic: &Topic) -> Result<crate::cycles::CycleLockGuard> {
    match crate::cycles::try_lock_cycle(topic) {
        Ok(guard) => Ok(guard),
        Err(crate::cycles::CyclesError::LockHeld { path, source }) => Err(UmbodError::Refused(format!(
            "failed to acquire per-topic flock at `{path}`: {source}; another `umbod` process is running"
        ))
        .into()),
        Err(other) => Err(anyhow::Error::new(other)
            .context(format!("failed to open lock file under `{}`", topic.root.display()))),
    }
}

/// Refuse if the working tree has any uncommitted, non-gitignored files,
/// other than `exempt_rel_path` when given.
///
/// This is the L3 honesty-contract gate: every artifact must trace to
/// a commit hash, so finish-cycle refuses to close on a tree where the
/// agent left work uncommitted. Gitignored paths are exempt by
/// definition (untracked exploratory state the PI deliberately
/// ignored); `exempt_rel_path` carves out exactly one additional
/// path — the active cycle's own `WORKLOG.md`, which the agent authors
/// in place and is sealed (not committed) by `write_cycle_files`. Every
/// other path is an offender.
///
/// `exempt_rel_path` is matched as a full repo-root-relative path
/// string (forward-slash form, e.g.
/// `__threads__/<slug>/cycles/cycle-NNN/WORKLOG.md`) — never a
/// suffix/prefix/filename match — so another topic's or a stale
/// cycle's WORKLOG is never accidentally swept into the exemption.
///
/// The check walks `git status` with `include_untracked(true)`,
/// `recurse_untracked_dirs(true)`, `include_ignored(false)`.
/// Submodules and `.git/`-internal noise are excluded so a project
/// that nests other git repos still passes when its outer tree is
/// clean.
///
/// On refusal, the diagnostic lists up to `MAX_REFUSAL_PATHS` offending
/// paths (truncated with `(... N more)` if longer) and surfaces as
/// [`UmbodError::Refused`] (`E_REFUSED`, exit code 7) — same shape as
/// the begin-cycle branch-precondition refuse.
///
/// # Errors
///
/// - [`UmbodError::Refused`] wrapping the offending-path list when the
///   tree has any untraced (non-gitignored, non-exempt) files;
/// - [`anyhow::Error`] from `Repository::statuses` for any libgit2
///   failure reading the working-tree status.
fn assert_clean_working_tree(repo: &Repository, exempt_rel_path: Option<&str>) -> Result<()> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true);
    let statuses = repo
        .statuses(Some(&mut opts))
        .context("failed to read git status for the finish-cycle L3 gate")?;

    let mut offenders: Vec<String> = Vec::new();
    for entry in statuses.iter() {
        let Some(raw_path) = entry.path() else {
            continue;
        };
        // Normalise to forward-slash form so the diagnostic is portable
        // across platforms. `git2` already returns POSIX-style
        // separators, but normalising here is cheap and keeps the
        // contract explicit.
        let normalized = raw_path.replace('\\', "/");
        if exempt_rel_path == Some(normalized.as_str()) {
            continue;
        }
        offenders.push(normalized);
    }

    if offenders.is_empty() {
        return Ok(());
    }

    Err(UmbodError::Refused(format_l3_refusal(&offenders)).into())
}

/// Maximum number of offending paths included in the L3 refusal
/// diagnostic. Long lists are truncated with a `(... N more)` line so
/// the stderr blob stays readable.
const MAX_REFUSAL_PATHS: usize = 10;

/// Render the L3-gate refusal message for an offending-paths list.
///
/// Format: one-line header, indented bullet list of paths (up to
/// [`MAX_REFUSAL_PATHS`]), trailing `(... N more)` if truncated, then a
/// short reminder that gitignored paths are exempt. The diagnostic
/// states the fact (these paths are untraced) and names no remedy, no
/// commit mechanism and no skill.
///
/// Separated from [`assert_clean_working_tree`] so tests can pin the
/// wording without rebuilding a libgit2 repo.
fn format_l3_refusal(offenders: &[String]) -> String {
    let mut out = String::new();
    out.push_str("working tree has untraced files:\n");
    for path in offenders.iter().take(MAX_REFUSAL_PATHS) {
        out.push_str("    ");
        out.push_str(path);
        out.push('\n');
    }
    if offenders.len() > MAX_REFUSAL_PATHS {
        let more = offenders.len() - MAX_REFUSAL_PATHS;
        out.push_str(&format!("    (... {more} more)\n"));
    }
    out.push_str("  Only gitignored paths are exempt.");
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
///
/// The state mutation is routed through [`can_transition`] so the FSM
/// table is the single source of truth: the trigger is derived from the
/// outcome (`ProposedResolution`/`Escalated` map to their eponymous
/// triggers; `Open`/`BlockedOnQuestions` map to `CycleCompleted`). The
/// invariant is that a cycle is always finished from `Active` (`umbod
/// next` selects only `active`/`pi-reviewed`; begin-cycle consumes
/// `pi-reviewed`→`active`; `umbod ask` no longer mutates STATUS
/// mid-cycle), so every reachable trigger has an edge. A finish on a
/// non-`Active` STATUS has no such edge and surfaces as a refusal rather
/// than a silent force-assign — the intended drift signal.
///
/// # Errors
///
/// Returns [`crate::state::TransitionError`] (as `anyhow`) when the
/// derived `(state, trigger)` pair has no FSM edge — i.e. the cycle was
/// finished from a state other than `Active`.
fn apply_cadence_and_outcome(
    status: &mut crate::state::StatusFrontmatter,
    args: &FinishCycleArgs,
) -> Result<()> {
    let milestone_outcome = matches!(
        args.outcome,
        CycleOutcome::Escalated | CycleOutcome::ProposedResolution | CycleOutcome::BlockedOnQuestions
    );
    let trigger = match args.outcome {
        CycleOutcome::ProposedResolution => Trigger::ProposedResolution,
        CycleOutcome::Escalated => Trigger::EscalationTriggered,
        CycleOutcome::Open | CycleOutcome::BlockedOnQuestions => Trigger::CycleCompleted,
    };
    let flip = match status.review_cadence {
        ReviewCadence::PerCycle => true,
        // EXPLICIT: on-milestones + Open outcome leaves the state alone
        // (typically Active). The cycle ended cleanly; no PI review is
        // required until the next milestone outcome.
        ReviewCadence::OnMilestones => milestone_outcome,
    };
    if flip {
        status.state = can_transition(status.state, trigger).with_context(|| {
            format!(
                "finish-cycle: refusing to complete topic from state `{}` \
                 (a cycle must be finished from `active`)",
                status.state
            )
        })?;
    }
    if matches!(args.outcome, CycleOutcome::ProposedResolution) {
        status.proposed_resolution = true;
    }
    if matches!(args.outcome, CycleOutcome::Escalated) {
        status.escalation_reason = args.escalation_reason.clone();
    }
    Ok(())
}

/// The stall-counter value that closing this cycle implies. Reads the
/// persisted counter; writes nothing (see [`stage_stall_counter`] and
/// [`apply_staged_stall_counter`] for how it is persisted).
///
/// Rules (R01 §"Stall detection"):
/// - Outcome == Open AND the signal class is NOT resolution-shaped (see
///   [`SignalClass::is_resolution_shaped`] — no PI signal observed since
///   begin-cycle, or only an ambient one) → persisted counter + 1.
/// - Otherwise → 0.
///
/// # Errors
///
/// Returns [`std::io::Error`] from [`read_stall_counter`].
fn next_stall_counter(
    topic_root: &Path,
    outcome: CycleOutcome,
    signal: &SignalClass,
) -> std::io::Result<u32> {
    let no_resolution = !signal.is_resolution_shaped();
    if matches!(outcome, CycleOutcome::Open) && no_resolution {
        Ok(read_stall_counter(topic_root)?.saturating_add(1))
    } else {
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
/// Stages, in order:
///
/// 1. Every file under `__threads__/<slug>/cycles/cycle-NNN/` (the
///    immutable cycle triple HANDOFF / ARTIFACTS / WORKLOG).
/// 2. The topic's `STATUS.md` (the cadence / stall update from step 4).
/// 3. For each `--roadmap-refs` entry: the ref file itself plus every
///    `README.md` from the ref's directory up to (and including)
///    `__roadmap__/<slug>/`. These are the files that `dirtree-rdm`
///    mutated during step 5 — the agent could not have committed them
///    before `finish-cycle` because they are mutated *inside*
///    finish-cycle. Refs outside `__roadmap__/<slug>/` produce a
///    one-line stderr warning and are skipped without aborting the
///    cycle.
///
/// `--artifacts` paths are NOT staged here: the L3 honesty-contract
/// gate requires them to be traced before this function runs, and
/// `ARTIFACTS.md` (in the cycle dir staged above) records them as
/// pointers. The asymmetry vs `--roadmap-refs` is intentional: the
/// agent owns artifact production (so the agent commits); `dirtree-rdm`
/// owns roadmap mutation (so the CLI commits its post-gate output).
///
/// libgit2 commits do not run hooks; this matches the bypass used by
/// [`crate::commands::pi::init`] and tests in temp repos that have no
/// `umbod` on PATH.
///
/// ## Scope discipline — deliberately NOT migrated to `commit_scoped`
///
/// Unlike every other protocol-commit site in the crate (`pi::ack`,
/// `llm::inbox_ack`, `llm::begin_cycle`'s `commit_paths`), this function
/// still builds its tree from the *live* on-disk index
/// (`scoped.index()` → `add_path` → `write_tree()`) rather than
/// [`crate::git_ops::commit_scoped`]'s fresh scratch index seeded from
/// `HEAD`. In isolation that shape has the same defect those sibling
/// sites were migrated to fix: `write_tree()` serialises the *entire*
/// index, so any unrelated staged file would ride into the close-cycle
/// commit's tree.
///
/// That leak is unreachable here, and only here, because
/// [`assert_clean_working_tree`] (the L3 gate, `finish_cycle.rs:976`,
/// `include_untracked(true)`, one exempt path — the active cycle's own
/// `WORKLOG.md`) runs before `commit_close_cycle` and refuses on any
/// staged OR unstaged OR untracked file. Verified empirically: staging
/// an unrelated file ahead of `finish-cycle` makes the L3 gate refuse
/// with `E_REFUSED: working tree has untraced files` before this
/// function is ever reached, so the live-index tree it eventually
/// builds is guaranteed to already match `HEAD` plus exactly the paths
/// staged below.
///
/// The migration is deferred by explicit decision (see
/// `__reports__/umbod_commit_scoped/01-notice_finish_cycle_scope_v0.md`),
/// not an oversight: it requires retyping
/// [`stage_roadmap_ref_mutations`] from mutating a `git2::Index` in
/// place to returning paths, and that function's silent-skip tolerance
/// for an absent roadmap file (see its own doc comment) has no
/// equivalent in `commit_scoped`, whose `add_path` errors and aborts
/// the whole cycle on a missing path. Retyping it without first adding
/// coverage for the missing-roadmap-file path would trade a latent,
/// gate-guarded leak for a *live* risk of crashing a cycle. If the L3
/// gate is ever relaxed or a new path reaches this commit ahead of it,
/// this safety property stops holding and the leak goes live — revisit
/// the migration at that point.
///
/// Returns the OID of the new commit so the caller can stamp the
/// lightweight cycle tag on it.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 failure (open, index,
/// signature, tree, commit).
fn commit_close_cycle(
    _repo: &Repository,
    project_root: &Path,
    topic: &Topic,
    cycle_n: u32,
    roadmap_refs: &[String],
    sig: &git2::Signature<'_>,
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

    // Roadmap-refs: dirtree-rdm mutated these files inside step 5 (post
    // L3 gate), so the agent could not have committed them ahead of
    // time. Stage each ref + every README.md from the ref's dir up to
    // (and including) `__roadmap__/<slug>/`. Foreign-prefix refs warn
    // and skip.
    stage_roadmap_ref_mutations(&mut index, project_root, &topic.slug, roadmap_refs)?;

    index.write().context("failed to write index")?;
    let tree_oid = index.write_tree().context("failed to write tree")?;
    let tree = scoped
        .find_tree(tree_oid)
        .context("failed to look up tree for close-cycle commit")?;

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
        .commit(Some("HEAD"), sig, sig, &message, &tree, &parents)
        .context("failed to create close-cycle commit")?;
    Ok(oid)
}

/// Stage the post-gate roadmap mutations produced by `dirtree-rdm`
/// into `index`.
///
/// `dirtree-rdm update` runs inside [`run_finish_cycle`] step 5, after
/// the L3 gate fires. It rewrites the ref leaf's status section and
/// every `README.md` from the ref's directory up to and including
/// `__roadmap__/<slug>/`. The agent could not have committed those
/// mutations ahead of the L3 gate because they had not happened yet;
/// the close commit stages them.
///
/// For each ref:
///
/// - If the ref path is not prefixed with `__roadmap__/<slug>/`, emit
///   a one-line stderr warning and skip (foreign-prefix refs are
///   recorded in HANDOFF metadata but their files are not the close
///   commit's responsibility).
/// - Stage the ref file itself.
/// - Walk from the ref's parent directory up to (and including)
///   `__roadmap__/<slug>/`, staging every `README.md` encountered.
///   This matches `dirtree-rdm`'s actual write pattern (the leaf plus
///   each ancestor README between the leaf and the campaign root).
/// - Missing files (ref or README does not exist on disk) are
///   silently skipped — `index.add_path` would error and abort the
///   cycle, but a missing roadmap file just means `dirtree-rdm` did
///   not actually update that path.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any libgit2 `add_path` failure on a
/// file that does exist on disk.
fn stage_roadmap_ref_mutations(
    index: &mut git2::Index,
    project_root: &Path,
    slug: &str,
    roadmap_refs: &[String],
) -> Result<()> {
    if roadmap_refs.is_empty() {
        return Ok(());
    }
    let campaign_rel = Path::new("__roadmap__").join(slug);
    let campaign_prefix = format!("__roadmap__/{slug}/");
    for raw_ref in roadmap_refs {
        let ref_norm = raw_ref.replace('\\', "/");
        if !ref_norm.starts_with(&campaign_prefix) {
            eprintln!(
                "umbod: warning: roadmap-ref `{ref_norm}` is outside `{campaign_prefix}`; \
                 recorded in HANDOFF but not staged by the close commit"
            );
            continue;
        }
        let ref_path = Path::new(&ref_norm);
        let ref_abs = project_root.join(ref_path);
        if ref_abs.is_file() {
            index
                .add_path(ref_path)
                .with_context(|| format!("failed to stage roadmap ref `{ref_norm}`"))?;
        }
        // Walk up from the ref's parent directory to (and including)
        // `__roadmap__/<slug>/`, staging every `README.md` along the
        // way. `dirtree-rdm` rewrites these as part of its update
        // pass.
        let mut cursor = ref_path.parent();
        while let Some(dir) = cursor {
            if !dir.starts_with(&campaign_rel) && dir != campaign_rel.as_path() {
                break;
            }
            let readme_rel = dir.join("README.md");
            let readme_abs = project_root.join(&readme_rel);
            if readme_abs.is_file() {
                index
                    .add_path(&readme_rel)
                    .with_context(|| format!("failed to stage `{}`", readme_rel.display()))?;
            }
            if dir == campaign_rel.as_path() {
                break;
            }
            cursor = dir.parent();
        }
    }
    Ok(())
}

/// Handler called from [`crate::commands::llm::finish_cycle`] (the shim),
/// with no author override.
///
/// Back-compat entry point; delegates to [`run_and_print_as`] with
/// `author = None`.
///
/// # Errors
///
/// Propagates errors from [`run_and_print_as`] verbatim.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn run_and_print(
    project_root: &Path,
    topic: &str,
    outcome: CycleOutcome,
    next_decision: &str,
    artifacts: &[String],
    roadmap_refs: &[String],
    escalation_reason: Option<&str>,
    no_tag: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_and_print_as(
        project_root,
        topic,
        outcome,
        next_decision,
        artifacts,
        roadmap_refs,
        escalation_reason,
        no_tag,
        None,
        mode,
        color,
    )
}

/// Handler called from [`mod@crate::commands::llm::finish_cycle`] (the shim),
/// with an optional author override.
///
/// Distilled to printing structured output / pretty text. Real work is
/// in [`run_finish_cycle_as`].
///
/// `author` is forwarded to [`run_finish_cycle_as`] and applied to all
/// cycle-path commits produced during finalization.
///
/// # Errors
///
/// Propagates errors from [`run_finish_cycle_as`] verbatim.
#[allow(clippy::too_many_arguments)]
pub fn run_and_print_as(
    project_root: &Path,
    topic: &str,
    outcome: CycleOutcome,
    next_decision: &str,
    artifacts: &[String],
    roadmap_refs: &[String],
    escalation_reason: Option<&str>,
    no_tag: bool,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let args = FinishCycleArgs {
        topic: topic.to_owned(),
        outcome,
        next_decision: next_decision.to_owned(),
        artifacts: artifacts.to_vec(),
        roadmap_refs: roadmap_refs.to_vec(),
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag,
    };
    let out = run_finish_cycle_as(&args, project_root, author)?;
    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string_pretty(&out)
            .context("failed to serialize finish-cycle output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("finish-cycle topic {t}", t = out.topic);
        let finalized = if out.already_finalized {
            " already finalized"
        } else {
            ""
        };
        let details_human = format!(
            "cycle-{cycle:03}{finalized} outcome={outcome:?} state={state}",
            cycle = out.cycle,
            outcome = out.outcome,
            state = out.state,
        );
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "finish-cycle",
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
        if out.stalled && !out.already_finalized {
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
