//! `umbod ack <topic>` — record a PI acknowledgement and commit pending PI edits.
//!
//! Two-phase handler:
//!
//! 1. **State step.** On a `needs-pi-review` topic, ack drives the FSM
//!    edge `needs-pi-review → pi-reviewed` ([`crate::state::Trigger::PiAck`])
//!    and resets the stall counter. The persisted `pi-reviewed` state is
//!    what makes the topic selection-eligible again (consumed back to
//!    `active` at the next `umbod begin-cycle`); there is no inferred
//!    marker. On any other accepted state (`active` / already-`pi-reviewed`
//!    / `stalled`, and `blocked` for legacy topics) ack leaves the state
//!    untouched and only commits edits.
//!
//! 2. **Commit step.** After the (optional) state write, the handler
//!    commits any pending edits to the four PI-mailbox files
//!    (`STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md` under
//!    `__threads__/<topic>/`) on the current branch with a
//!    `pi-ack(<topic>): <summary>` message. The PI's natural workflow
//!    is "edit files; tell umbod I'm done." Folding the commit into
//!    the ack lets the PI run one command instead of two
//!    (`git commit` + `umbod ack`). A `needs-pi-review → pi-reviewed`
//!    state write is itself one of the staged STATUS edits, so it rides
//!    the same commit. Multiple back-to-back acks remain idempotent: a
//!    second ack on the resulting `pi-reviewed` topic is a no-op on state
//!    and, when no PI files differ from `HEAD`, makes no commit. Unrelated
//!    staged or unstaged changes elsewhere in the working tree are left
//!    alone — [`crate::git_ops::commit_scoped`] builds the commit tree
//!    from a fresh scratch index seeded from `HEAD`, so content the PI
//!    happened to have `git add`-ed for some other path is never seeded
//!    into it and cannot ride into the pi-ack commit.
//!
//! ### Index-consistency guarantee
//!
//! The commit step is a thin wrapper over
//! [`crate::git_ops::commit_scoped`], which — unlike a hand-rolled
//! scratch-index commit — refreshes the repository's on-disk index for
//! exactly the PI files it just committed. This is not cosmetic: a
//! commit created via libgit2's `Repository::commit` alone (the
//! shape this handler used before migrating onto `commit_scoped`)
//! leaves the on-disk index pointing at each file's PRE-commit blob,
//! so `git status` reports a phantom `MM` on files that are actually
//! byte-identical to the new `HEAD`. That phantom dirt trips
//! `checkout_branch`'s dirty-tree gate on the very next `begin-cycle`,
//! and the gate's own "commit or stash" recovery hint is
//! undischargeable in that state — there is genuinely nothing to
//! commit, and `git add -A && git commit` reports exactly that.
//! Routing through `commit_scoped` is what makes the repository
//! actually clean after `ack`, not just apparently committed.
//!
//! Refusal rules (mirrors the leaf spec):
//! - `paused` and `closed` topics require explicit `umbod resume` /
//!   `umbod reopen`. Silently sending them an ack would conflict with
//!   the PI's earlier explicit pause / close intent, so this handler
//!   refuses up front rather than relying on the FSM's later edge
//!   rejection. The refusal happens BEFORE the state write and BEFORE
//!   the commit step.
//!
//! ## Hook bypass on the ack-commit
//!
//! Like the other PI lifecycle commands (`init` / `pause` / `resume` /
//! `close` / `priority`), the ack-commit is created via libgit2, which
//! does NOT run git hooks. This is deliberate so that tests in
//! temporary repositories — where the `umbod` binary may not be on
//! `PATH` inside the temp tree — do not flake on the pre-commit
//! hook attempting to spawn `umbod validate`. The PI's filesystem
//! state is unchanged by the commit (it just durably records what
//! was already on disk), so the auto-flip classifier's filesystem-
//! based view remains identical before and after.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use git2::{Repository, Status};
use serde_json::{json, Value};

use crate::commits::CommitType;
use crate::identity::AuthorOverride;
use crate::state::{
    can_transition, parse_status, reset_stall_counter, write_status, TopicState, Trigger,
};
use crate::cli::OutputMode;
use crate::topics::load_topic;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// Short label for each of the four PI-mailbox files. The `(stem,
/// filename)` pairing lets the commit-summary builder spell the
/// stem-only form (e.g. `INTENT`) while the staging code uses the
/// filename form (e.g. `INTENT.md`). The order is the canonical
/// STATUS / INTENT / INBOX / QUESTIONS reading order used everywhere
/// else in the codebase.
const PI_FILES: [(&str, &str); 4] = [
    ("STATUS", "STATUS.md"),
    ("INTENT", "INTENT.md"),
    ("INBOX", "INBOX.md"),
    ("QUESTIONS", "QUESTIONS.md"),
];

/// Run the `umbod ack <topic>` command with no author override.
///
/// Back-compat shim used by tests; delegates to [`run_ack_as`] with
/// `author = None` so the existing call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_ack_as`].
#[allow(dead_code)]
pub fn run_ack(topic: &str, project_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    run_ack_as(topic, project_root, None, mode, color)
}

/// Run the `umbod ack <topic>` command against a project root.
///
/// `project_root` is the project's main checkout — the same path
/// `umbod` resolves from the cwd at CLI invocation. Post-amendment-A1
/// the four PI files live under `<project_root>/__threads__/<topic>/`
/// on `main` (no per-topic worktree), so the STATUS write and any
/// `pi-ack(<topic>): ...` commit both land in the same repository.
///
/// `author` overrides the resolved PI identity on the pi-ack commit;
/// `None` falls back to `user.*` (or the synthetic `umbod` fallback).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `STATUS.md` is missing or malformed (propagated from
///   [`parse_status`]);
/// - the topic state is `paused` or `closed`;
/// - any I/O failure during the STATUS write or stall-counter reset;
/// - any libgit2 failure during the commit step (open repo, status,
///   index, tree, commit). The STATUS write in step 3 is preserved on
///   commit-step failure — it remains on disk so the next ack can retry
///   the commit step against the same filesystem state.
pub fn run_ack_as(topic: &str, project_root: &Path, author: Option<&AuthorOverride>, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // Branch-alignment gate: PI mutations land on `main` per protocol.
    // Opening the repo is opportunistic — synthetic-topic tests use a
    // non-git tempdir, so a failure here means "no repo, no gate to
    // enforce" rather than a hard error. See cmd_ack tests.
    crate::git_ops::try_assert_working_branch(project_root)?;
    let loaded = load_topic(project_root, topic).map_err(UmbodError::from)?;
    let (topic_root, status_path) = (loaded.root, loaded.status_path);
    // INTERLEAVE: `.map_err(UmbodError::from)` runs before the existing
    // `.with_context(...)` so the slug context is preserved without a
    // second "topic" mention beyond what this pre-existing context
    // already carries (see the campaign Gotchas).
    let (status, body) = parse_status(&status_path)
        .map_err(UmbodError::from)
        .with_context(|| format!("failed to read STATUS for topic `{topic}`"))?;

    match status.state {
        // EXPLICIT: closed and paused are PI-intent states. The PI
        // ran an explicit lifecycle command to put the topic there;
        // ack would be ambiguous (does it mean "I changed my mind,
        // resume this" or "noted, keep paused"?). Force the PI to
        // disambiguate via `umbod resume` / `umbod reopen`.
        TopicState::Closed => {
            return Err(UmbodError::Refused(format!(
                "refusing to ack topic `{topic}`: state is `closed`. \
                 Run `umbod reopen {topic} --confirm` first if you want \
                 to reactivate it."
            ))
            .into());
        }
        TopicState::Paused => {
            return Err(UmbodError::Refused(format!(
                "refusing to ack topic `{topic}`: state is `paused`. \
                 Run `umbod resume {topic}` first if you want to \
                 reactivate it."
            ))
            .into());
        }
        // EXPLICIT: every other state accepts the ack as a commit of
        // pending PI edits. Only `needs-pi-review` carries an FSM
        // transition (→ `pi-reviewed`, below); the rest leave the state
        // untouched (there is no `PiAck` edge from them, and the marker
        // that used to be written is gone). In particular `stalled` is
        // NOT lifted by ack — only `umbod resume` exits it. `blocked` is
        // included here only for legacy topics carrying that persisted
        // state from before auto-flip was retired — nothing produces it
        // going forward.
        _ => {}
    }

    // Synchronous FSM transition: an explicit `umbod ack` on a topic
    // awaiting review records the PI's acknowledgement as a persisted
    // `pi-reviewed` state (the LLM picks it up like `active` and consumes
    // it at begin-cycle) and resets the stall counter — ack is a
    // resolution signal, so the deferred-decision brake starts fresh.
    let new_state = if status.state == TopicState::NeedsPiReview {
        // EXPLICIT: unreachable in practice — the FSM's only edge
        // labelled `PiAck` is `(NeedsPiReview, PiAck) => PiReviewed`
        // (see `src/state.rs`'s `can_transition`), and this branch only
        // calls `can_transition` when `status.state ==
        // TopicState::NeedsPiReview`. Kept typed (rather than deleted)
        // per the leaf spec's enumeration of ack.rs's three refusals, and
        // as a defensive guard should a future FSM edit narrow that edge.
        let to = can_transition(status.state, Trigger::PiAck).map_err(|e| {
            UmbodError::Refused(format!(
                "refusing to ack topic `{topic}` (state {}): {e}",
                status.state
            ))
        })?;
        let mut next = status;
        next.state = to;
        write_status(&status_path, &next, &body)
            .with_context(|| format!("failed to write STATUS for topic `{topic}`"))?;
        reset_stall_counter(&topic_root)
            .with_context(|| format!("failed to reset stall counter for topic `{topic}`"))?;
        to
    } else {
        status.state
    };

    // Commit step is opportunistic: if the project_root is not a git
    // repository (e.g. the legacy cmd_ack tests that use `tempdir()`
    // without `git init`), skip the commit cleanly. The STATUS state
    // change (when any) is one of the staged PI-file edits.
    let commit_outcome = match Repository::open(project_root) {
        Ok(repo) => commit_pending_pi_edits(&repo, topic, author)?,
        Err(_) => CommitOutcome::NoRepo,
    };

    print_ack_summary(topic, new_state, &commit_outcome, mode, color);
    Ok(())
}

/// Outcome of the post-marker commit step.
///
/// Distinguishes "no repo / nothing to do" (the legacy synthetic-
/// topic test path) from "repo exists, nothing to commit" (the
/// idempotent re-ack path) from "commit landed". The summary
/// printer translates these into the human and JSON forms.
#[derive(Debug, Clone)]
enum CommitOutcome {
    /// `project_root` is not a git repository — commit step skipped.
    /// Treated identically to `NoChanges` in the printed summary; only
    /// the JSON `commit` field stays `null`.
    NoRepo,
    /// Repo exists but no PI files differ from `HEAD` — no commit was
    /// created.
    NoChanges,
    /// A `pi-ack(<topic>): ...` commit was created.
    Committed {
        /// Hex SHA of the new commit.
        sha: String,
        /// Stem labels (e.g. `INTENT`) of the files actually staged.
        files: Vec<&'static str>,
    },
}

/// Stage and commit any pending PI-file edits for `topic`.
///
/// Returns [`CommitOutcome::NoChanges`] when none of the four PI
/// files differ from `HEAD`; otherwise stages exactly those that
/// differ via `index.add_path` and creates a single
/// `pi-ack(<topic>): <summary>` commit on the current branch via
/// libgit2.
fn commit_pending_pi_edits(repo: &Repository, topic: &str, author: Option<&AuthorOverride>) -> Result<CommitOutcome> {
    // The four PI-file paths relative to the project root. Used
    // both for `status_file` (diff probe) and `index.add_path`
    // (selective stage).
    let topic_rel = Path::new("__threads__").join(topic);
    let candidates: Vec<(&'static str, PathBuf)> = PI_FILES
        .iter()
        .map(|(stem, name)| (*stem, topic_rel.join(name)))
        .collect();

    // Probe each candidate via `status_file`. A `git2::Status` flag
    // set covering any of `WT_NEW`, `WT_MODIFIED`, `INDEX_NEW`,
    // `INDEX_MODIFIED`, `WT_TYPECHANGE`, `INDEX_TYPECHANGE` means
    // there is something to commit. Files not yet under version
    // control surface as `WT_NEW` — relevant if a previous ack ran
    // before the post-A1 init landed the four PI files on main.
    //
    // BORROW: `rel.as_path()` gives `&Path` for the libgit2 API
    // without taking ownership of the `PathBuf`.
    let pending: Vec<(&'static str, PathBuf)> = candidates
        .into_iter()
        .filter_map(|(stem, rel)| match repo.status_file(rel.as_path()) {
            Ok(flags) if status_is_pending(flags) => Some((stem, rel)),
            // EXPLICIT: a missing-from-disk PI file (e.g. STATUS.md
            // never created) surfaces here as a libgit2 error or as a
            // benign "current" status. Either way it is not a pending
            // change we should commit; skip silently. The handler
            // surfaced an error earlier if STATUS.md was missing
            // (parse_status fails); the other three tolerate absence
            // for the legacy-test path.
            _ => None,
        })
        .collect();

    if pending.is_empty() {
        return Ok(CommitOutcome::NoChanges);
    }

    // Attribute the pi-ack commit to the PI's git identity (`user.*`),
    // falling back to the synthetic `umbod` identity when unset. Mirrors
    // `commands::pi::init`.
    let sig = crate::identity::pi_signature(repo, author)?;

    let stems: Vec<&'static str> = pending.iter().map(|(s, _)| *s).collect();
    let summary = build_ack_summary(&stems);
    let paths: Vec<PathBuf> = pending.into_iter().map(|(_stem, rel)| rel).collect();

    // `commit_scoped` owns both the tree-building (scratch index
    // seeded from HEAD, overlaying only `paths` — the scope
    // discipline the previous inline implementation also had) AND the
    // post-commit on-disk index refresh the previous implementation
    // was missing. `paths` is non-empty here (checked above), so
    // `Ok(None)` cannot occur; the branch is belt-and-braces should
    // that invariant ever change.
    let oid = crate::git_ops::commit_scoped(
        repo,
        &paths,
        &sig,
        CommitType::PiAck,
        topic,
        &summary,
    )
    .context("failed to create pi-ack commit")?;

    match oid {
        Some(oid) => Ok(CommitOutcome::Committed {
            sha: oid.to_string(),
            files: stems,
        }),
        None => Ok(CommitOutcome::NoChanges),
    }
}

/// Test whether a [`git2::Status`] flag set indicates a change worth
/// committing for ack-purposes.
///
/// Considers both worktree-vs-index and index-vs-HEAD differences so
/// a PI who already pre-staged some edits (`git add INTENT.md`) is
/// not silently bypassed.
const fn status_is_pending(flags: Status) -> bool {
    flags.intersects(
        Status::WT_NEW
            .union(Status::WT_MODIFIED)
            .union(Status::WT_TYPECHANGE)
            .union(Status::INDEX_NEW)
            .union(Status::INDEX_MODIFIED)
            .union(Status::INDEX_TYPECHANGE),
    )
}

/// Build the one-line commit summary for a `pi-ack(<topic>): ...`
/// commit.
///
/// When all four PI files were committed, returns the canonical
/// `"acknowledge review"`. Otherwise lists the stems that were
/// actually staged in canonical order, e.g. `"acknowledge review
/// (INTENT, INBOX)"`. Kept ≤72 chars by construction (the longest
/// possible suffix is `"acknowledge review (STATUS, INTENT, INBOX,
/// QUESTIONS)"` at 50 chars — well under the budget).
fn build_ack_summary(stems: &[&'static str]) -> String {
    if stems.len() == PI_FILES.len() {
        "acknowledge review".to_owned()
    } else {
        format!("acknowledge review ({})", stems.join(", "))
    }
}

/// Print the success summary in human, LLM, or JSON form.
fn print_ack_summary(topic: &str, state: TopicState, outcome: &CommitOutcome, mode: OutputMode, color: &ColorConfig) {
    let verb_object = format!("ack topic {topic}");
    let state_str = state.to_string();
    let (details_human, details_json) = match outcome {
        CommitOutcome::Committed { sha, files } => {
            // INDEX: short SHA is the first 7 hex chars; the OID is
            // always 40 chars long, so this slice is in-range.
            let short = &sha[..7];
            let n = files.len();
            let plural = if n == 1 { "" } else { "s" };
            let human = format!("→ {state_str}; {n} file{plural} committed ({short})");
            let json_payload: Value = json!({
                "state": state_str,
                "commit": sha,
                "files_committed": files,
            });
            (human, json_payload)
        }
        CommitOutcome::NoChanges | CommitOutcome::NoRepo => {
            let human = format!("→ {state_str} (no pending edits)");
            let files: [&str; 0] = [];
            let json_payload: Value = json!({
                "state": state_str,
                "commit": Value::Null,
                "files_committed": files,
            });
            (human, json_payload)
        }
    };
    println!(
        "{}",
        render_summary(SummaryArgs {
            command: "ack",
            topic: Some(topic),
            verb_object: &verb_object,
            details_human: &details_human,
            details_json,
            mode,
            color,
            transition: None,
            details_cap: None,
        }),
    );
}
