//! `umbod abort-cycle <topic>` — discard an open cycle directory.
//!
//! Step 4 of the cmd-llm-cycle leaf. Removes `cycles/cycle-NNN/` for a
//! cycle that `begin-cycle` opened and `finish-cycle` never finished.
//!
//! Refusal contract (tag-independent, see [`crate::cycles::cycle_seal`]):
//! - If the latest cycle is [`CycleSeal::Finalized`] (its tag exists, or
//!   its HANDOFF.md / ARTIFACTS.md are committed with a close commit or
//!   hash ref) or [`CycleSeal::CommittedUnsealed`], abort refuses with
//!   [`UmbodError::Refused`] (exit 7). The message states the cycle, the
//!   close commit and the tag as facts and names no command. The
//!   replay-from-git invariant rules out reaching back into a finalized
//!   cycle, and a missing tag (tags are not pushed by default) proves
//!   nothing about whether a cycle was finished.
//! - If no cycle directory exists at all, abort succeeds as a no-op.
//!
//! The cycle dir is deleted with `fs::remove_dir_all` after a
//! best-effort chmod-clear pass on the read-only HANDOFF / ARTIFACTS /
//! WORKLOG files left by a partial finish-cycle write. Any flock at
//! `<topic.root>/.umbod/cycle.lock` is released as a side effect of
//! deleting it (we delete the lock file along with the cycle dir's
//! parent metadata; new finish-cycle runs recreate the lock fresh).

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::{
    cycle_dir_path, cycle_seal, latest_cycle, short_oid, try_lock_cycle, CycleLockGuard, CycleSeal, CyclesError,
};
use crate::topics::Topic;
use crate::git_ops::cycle_tag_name;
use crate::topics::enumerate_topics;
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::json::{render_summary, SummaryArgs};

/// Structured JSON output of `umbod abort-cycle`.
#[derive(Debug, Clone, Serialize)]
pub struct AbortCycleOutput {
    /// Topic slug.
    pub topic: String,
    /// Cycle number that was discarded, or `None` if there was nothing
    /// to abort.
    pub cycle: Option<u32>,
    /// Absolute path of the directory that was removed (`None` when
    /// `cycle` is `None`).
    pub removed_path: Option<std::path::PathBuf>,
}

/// Run `umbod abort-cycle` end-to-end.
///
/// `project_root` is the project's git root. Tests pass a
/// `tempdir()` here.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - the topic is not present under `__threads__/`;
/// - opening the git repository fails;
/// - the latest cycle is finalized or committed-unsealed (refused with
///   [`UmbodError::Refused`] rather than corrupting the replay-from-git
///   invariant);
/// - `fs::remove_dir_all` fails for any non-permission reason.
pub fn run_abort_cycle(project_root: &Path, topic_slug: &str) -> Result<AbortCycleOutput> {
    let topics = enumerate_topics(project_root).map_err(UmbodError::from)?;
    let topic = crate::commands::shared::find_topic(&topics, topic_slug)?;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    // Find the latest on-disk cycle. None → nothing to abort.
    let Some(cycle_n) = latest_cycle(topic)
        .with_context(|| format!("failed to enumerate cycles for `{topic_slug}`"))?
    else {
        return Ok(AbortCycleOutput {
            topic: topic.slug.clone(),
            cycle: None,
            removed_path: None,
        });
    };

    // Take the per-topic cycle lock before classifying or deleting: a
    // finish-cycle that is mid-flight holds it, and its cycle still
    // classifies as Open (files written, not yet committed).
    let _lock = lock_cycle_or_refuse(topic, cycle_n)?;

    // Refuse unless the cycle is genuinely Open. The verdict is derived
    // from git facts, not from the tag alone: in a clone made without
    // tags a finished cycle has no tag either.
    let tag = cycle_tag_name(&topic.slug, cycle_n);
    let seal = cycle_seal(topic, &repo, cycle_n)
        .with_context(|| format!("failed to classify cycle-{cycle_n:03} of `{topic_slug}`"))?;
    // EXHAUSTIVE: only `Open` falls through to deletion; both sealed
    // variants refuse.
    match seal {
        CycleSeal::Open => {}
        CycleSeal::Finalized { tagged, close_commit } => {
            let close = close_commit.map_or_else(
                || "no close commit found".to_owned(),
                |oid| format!("close commit {}", short_oid(oid)),
            );
            let tag_state = if tagged { "exists" } else { "is absent" };
            return Err(UmbodError::Refused(format!(
                "cycle-{cycle_n:03} of topic `{topic_slug}` is finalized ({close}; \
                 tag {tag} {tag_state}); its directory is not removed",
            ))
            .into());
        }
        CycleSeal::CommittedUnsealed => {
            return Err(UmbodError::Refused(format!(
                "cycle-{cycle_n:03} of topic `{topic_slug}` has HANDOFF.md and ARTIFACTS.md \
                 committed in HEAD but no close commit (tag {tag} is absent); \
                 its directory is not removed",
            ))
            .into());
        }
    }

    let target = cycle_dir_path(topic, cycle_n);
    if !target.exists() {
        return Ok(AbortCycleOutput {
            topic: topic.slug.clone(),
            cycle: None,
            removed_path: None,
        });
    }

    // Best-effort writable flip on read-only files (left over from a
    // partial finish-cycle that ran the chmod step but crashed before
    // tagging). Failures are silently ignored; the subsequent
    // `remove_dir_all` will surface a typed error if anything is
    // genuinely undeletable.
    relax_readonly_recursive(&target);

    fs::remove_dir_all(&target).with_context(|| {
        format!(
            "failed to discard cycle directory `{}`",
            target.display()
        )
    })?;

    Ok(AbortCycleOutput {
        topic: topic.slug.clone(),
        cycle: Some(cycle_n),
        removed_path: Some(target),
    })
}

/// Take the cycle lock without blocking, or refuse with a fact-only
/// message naming the lock file and stating the cycle was not touched.
///
/// Shared with `begin-cycle --abort-prior`.
///
/// # Errors
///
/// - [`UmbodError::Refused`] when another process holds the lock.
/// - [`anyhow::Error`] when the lock file cannot be opened.
pub(crate) fn lock_cycle_or_refuse(topic: &Topic, cycle_n: u32) -> Result<CycleLockGuard> {
    match try_lock_cycle(topic) {
        Ok(guard) => Ok(guard),
        // EXHAUSTIVE: LockHeld is the refusal; every other variant is an
        // unexpected failure to open the lock and propagates unchanged.
        Err(CyclesError::LockHeld { path, .. }) => Err(UmbodError::Refused(format!(
            "cycle lock {path} is held by another umbod process; \
             cycle-{cycle_n:03} was not touched"
        ))
        .into()),
        Err(other) => Err(anyhow::Error::new(other)
            .context(format!("failed to take the cycle lock for `{}`", topic.slug))),
    }
}

/// Walk `dir` recursively and clear the read-only bit on every regular
/// file so a subsequent `remove_dir_all` can unlink them.
///
/// All errors are silently ignored — this is a best-effort hint to the
/// platform; if it fails, the subsequent `remove_dir_all` will surface
/// a typed error to the caller.
fn relax_readonly_recursive(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            relax_readonly_recursive(&path);
        } else if let Ok(perms) = fs::metadata(&path).map(|m| m.permissions()) {
            let mut perms = perms;
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(&path, perms);
        }
    }
}

/// Handler called from [`crate::commands::llm::abort_cycle`] (the shim).
///
/// Pretty-prints or JSON-serializes the result of [`run_abort_cycle`].
///
/// # Errors
///
/// Propagates errors from [`run_abort_cycle`] verbatim.
pub fn run_and_print(project_root: &Path, topic: &str, mode: OutputMode, color: &ColorConfig) -> Result<()> {
    let out = run_abort_cycle(project_root, topic)?;
    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string_pretty(&out)
            .context("failed to serialize abort-cycle output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("abort-cycle topic {topic}");
        let details_human = match out.cycle {
            Some(n) => {
                let path_str = out
                    .removed_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                format!("cycle-{n:03} discarded ({path_str})")
            }
            None => "no cycle to abort".to_owned(),
        };
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "abort-cycle",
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
    }
    Ok(())
}
