//! `wkas ack <topic>` — record a PI acknowledgement and commit pending PI edits.
//!
//! Two-phase handler:
//!
//! 1. **State step.** On a `needs-pi-review` topic, ack drives the FSM
//!    edge `needs-pi-review → pi-reviewed` ([`crate::state::Trigger::PiAck`])
//!    and resets the stall counter. The persisted `pi-reviewed` state is
//!    what makes the topic wake-eligible again (consumed back to `active`
//!    at the next `wkas begin-cycle`); there is no inferred marker. On any
//!    other accepted state (`active` / already-`pi-reviewed` / `blocked` /
//!    `stalled`) ack leaves the state untouched and only commits edits.
//!
//! 2. **Commit step.** After the (optional) state write, the handler
//!    commits any pending edits to the four PI-mailbox files
//!    (`STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md` under
//!    `__threads__/<topic>/`) on the current branch with a
//!    `pi-ack(<topic>): <summary>` message. The PI's natural workflow
//!    is "edit files; tell wkas I'm done." Folding the commit into
//!    the ack lets the PI run one command instead of two
//!    (`git commit` + `wkas ack`). A `needs-pi-review → pi-reviewed`
//!    state write is itself one of the staged STATUS edits, so it rides
//!    the same commit. Multiple back-to-back acks remain idempotent: a
//!    second ack on the resulting `pi-reviewed` topic is a no-op on state
//!    and, when no PI files differ from `HEAD`, makes no commit. Unrelated
//!    staged or unstaged changes elsewhere in the working tree are left
//!    alone — the commit step stages only the four PI files via
//!    `index.add_path`, never `add_all`.
//!
//! Refusal rules (mirrors the leaf spec):
//! - `paused` and `closed` topics require explicit `wkas resume` /
//!   `wkas reopen`. Silently sending them an ack would conflict with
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
//! temporary repositories — where the `wkas` binary may not be on
//! `PATH` inside the temp tree — do not flake on the pre-commit
//! hook attempting to spawn `wkas validate`. The PI's filesystem
//! state is unchanged by the commit (it just durably records what
//! was already on disk), so the auto-flip classifier's filesystem-
//! based view remains identical before and after.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::{Repository, Status};
use serde_json::{json, Value};

use crate::commits::{format_message, CommitType};
use crate::state::{
    can_transition, parse_status, reset_stall_counter, write_status, TopicState, Trigger,
};
use crate::cli::OutputMode;
use crate::ux::color::ColorConfig;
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

/// Run the `wkas ack <topic>` command against a project root.
///
/// `project_root` is the project's main checkout — the same path
/// `wkas` resolves from the cwd at CLI invocation. Post-amendment-A1
/// the four PI files live under `<project_root>/__threads__/<topic>/`
/// on `main` (no per-topic worktree), so the STATUS write and any
/// `pi-ack(<topic>): ...` commit both land in the same repository.
///
/// Steps:
/// 1. Read `STATUS.md` to obtain the current state.
/// 2. Refuse if the topic is `paused` or `closed`.
/// 3. If the topic is `needs-pi-review`, transition it to `pi-reviewed`
///    (FSM edge [`Trigger::PiAck`]), persist STATUS, and reset the stall
///    counter. Other accepted states leave the state unchanged.
/// 4. If `project_root` is a git repository, diff the four PI files
///    against `HEAD`. If at least one shows pending changes (including the
///    STATUS state write from step 3), stage just those four (selectively
///    — never `add_all`) and create a `pi-ack(<topic>): <summary>` commit
///    via libgit2. If none differ, skip the commit entirely (no
///    `--allow-empty`).
/// 5. Print the confirmation line.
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
pub fn run_ack(topic: &str, project_root: &Path, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    // Branch-alignment gate: PI mutations land on `main` per protocol.
    // Opening the repo is opportunistic — synthetic-topic tests use a
    // non-git tempdir, so a failure here means "no repo, no gate to
    // enforce" rather than a hard error. See cmd_ack tests.
    if let Ok(repo) = Repository::open(project_root) {
        crate::git_ops::assert_head_on_main(&repo)?;
    }
    let topic_root = project_root.join("__threads__").join(topic);
    let status_path = topic_root.join("STATUS.md");
    let (status, body) = parse_status(&status_path)
        .with_context(|| format!("failed to read STATUS for topic `{topic}`"))?;

    match status.state {
        // EXPLICIT: closed and paused are PI-intent states. The PI
        // ran an explicit lifecycle command to put the topic there;
        // ack would be ambiguous (does it mean "I changed my mind,
        // resume this" or "noted, keep paused"?). Force the PI to
        // disambiguate via `wkas resume` / `wkas reopen`.
        TopicState::Closed => {
            return Err(anyhow!(
                "refusing to ack topic `{topic}`: state is `closed`. \
                 Run `wkas reopen {topic} --confirm` first if you want \
                 to reactivate it."
            ));
        }
        TopicState::Paused => {
            return Err(anyhow!(
                "refusing to ack topic `{topic}`: state is `paused`. \
                 Run `wkas resume {topic}` first if you want to \
                 reactivate it."
            ));
        }
        // EXPLICIT: every other state accepts the ack. Only
        // `needs-pi-review` carries an FSM transition (→ `pi-reviewed`,
        // below); `active` / already-`pi-reviewed` / `blocked` / `stalled`
        // accept the ack as a commit of pending PI edits but leave the
        // state untouched (there is no `PiAck` edge from them, and the
        // marker that used to be written is gone). In particular `stalled`
        // is NOT lifted by ack — only `wkas resume` exits it.
        TopicState::Active
        | TopicState::NeedsPiReview
        | TopicState::PiReviewed
        | TopicState::Blocked
        | TopicState::Stalled => {}
    }

    // Synchronous FSM transition: an explicit `wkas ack` on a topic
    // awaiting review records the PI's acknowledgement as a persisted
    // `pi-reviewed` state (the LLM picks it up like `active` and consumes
    // it at begin-cycle) and resets the stall counter — ack is a
    // resolution signal, so the deferred-decision brake starts fresh.
    let new_state = if status.state == TopicState::NeedsPiReview {
        let to = can_transition(status.state, Trigger::PiAck).map_err(|e| {
            anyhow!("refusing to ack topic `{topic}` (state {}): {e}", status.state)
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
        Ok(repo) => commit_pending_pi_edits(&repo, topic)?,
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
fn commit_pending_pi_edits(repo: &Repository, topic: &str) -> Result<CommitOutcome> {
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

    // Build the commit tree by starting from HEAD's tree and
    // overlaying ONLY the four PI files' working-tree contents. Using
    // a scratch in-memory `git2::Index` (rather than mutating the
    // repo's on-disk index) is what gives the ack-commit its "scope
    // discipline": any other staged changes in the user's index —
    // e.g. an unrelated `draft.md` already `git add`-ed — are simply
    // not seeded into our scratch index, so they cannot leak into
    // the commit's tree. The user's on-disk index file is left
    // completely untouched; a subsequent manual `git commit` will
    // still see those staged changes ready to go.
    //
    // libgit2's `Index::add_path` resolves the input path against
    // the index's workdir, which a fresh `Index::new()` does not
    // have. To stage by content without that ambiguity we go via
    // `repo.blob(...)` (writes a blob into the repo's odb) and then
    // construct an `IndexEntry` manually. The repo's `blob` API
    // takes the bytes directly, so we do not depend on the index
    // knowing where the workdir lives.
    let head_tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
    let mut scratch = git2::Index::new().context("failed to create scratch index")?;
    if let Some(tree) = &head_tree {
        scratch
            .read_tree(tree)
            .context("failed to seed scratch index from HEAD tree")?;
    }
    let workdir = repo
        .workdir()
        .ok_or_else(|| anyhow!("repository has no workdir; cannot read PI files"))?;
    for (_stem, rel) in &pending {
        let abs = workdir.join(rel);
        let bytes = fs::read(&abs)
            .with_context(|| format!("failed to read `{}`", abs.display()))?;
        let blob_oid = repo
            .blob(&bytes)
            .with_context(|| format!("failed to write blob for `{}`", rel.display()))?;
        // BORROW: `rel.to_string_lossy()` allocates only when the
        // path contains non-UTF-8 bytes (never the case under
        // `__threads__/<slug>/<NAME>.md`); the resulting `Cow` is
        // consumed immediately into the entry's owned byte vec.
        let path_str = rel.to_string_lossy();
        // CAST: blob length on a sane filesystem fits in `u32`
        // (PI files are short markdown). A >4 GiB INTENT.md would
        // imply a bug elsewhere; truncation here would silently
        // mismatch the index entry's `file_size` against the blob.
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
    }
    let tree_oid = scratch
        .write_tree_to(repo)
        .context("failed to write tree from scratch index")?;
    let tree = repo.find_tree(tree_oid).context("failed to look up tree")?;

    // Synthesize a stable signature so ack does not depend on
    // user.name / user.email being set. Mirrors `commands::pi::init`.
    let sig = git2::Signature::now("wkas", "wkas@invalid.local")
        .context("failed to build commit signature")?;

    let parent_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let stems: Vec<&'static str> = pending.iter().map(|(s, _)| *s).collect();
    let summary = build_ack_summary(&stems);
    let message = format_message(CommitType::PiAck, topic, &summary);
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create pi-ack commit")?;

    Ok(CommitOutcome::Committed {
        sha: oid.to_string(),
        files: stems,
    })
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
        }),
    );
}
