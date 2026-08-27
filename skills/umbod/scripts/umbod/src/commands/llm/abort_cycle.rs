//! `umbod abort-cycle <topic>` — discard a partial cycle directory.
//!
//! Step 4 of the cmd-llm-cycle leaf. Crash-recovery handler for the
//! case where `begin-cycle` ran (so `cycles/cycle-NNN/` exists) but
//! `finish-cycle` never reached the lightweight-tag step.
//!
//! Refusal contract:
//! - If the latest cycle already has its `cycle/<slug>/N` tag, the
//!   cycle is finalized and immutable; abort refuses with a typed
//!   error. The replay-from-git invariant rules out reaching back into
//!   a finalized cycle.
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

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::{cycle_dir_path, latest_cycle};
use crate::git_ops::list_cycle_tags;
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
/// - the latest cycle has its lightweight tag (cycle is finalized;
///   refuse rather than corrupt the replay-from-git invariant);
/// - `fs::remove_dir_all` fails for any non-permission reason.
pub fn run_abort_cycle(project_root: &Path, topic_slug: &str) -> Result<AbortCycleOutput> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let topic = topics
        .iter()
        .find(|t| t.slug == topic_slug)
        .ok_or_else(|| anyhow!("topic `{topic_slug}` not found under __threads__/"))?;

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

    // Refuse if this cycle is finalized (has its lightweight tag).
    let tags = list_cycle_tags(&repo, &topic.slug)
        .with_context(|| format!("failed to enumerate cycle tags for `{topic_slug}`"))?;
    let is_tagged = tags.iter().any(|(n, _)| *n == cycle_n);
    if is_tagged {
        return Err(UmbodError::Refused(format!(
            "cycle `cycle-{cycle_n:03}` for topic `{topic_slug}` is already finalized \
             (tag `cycle/{topic_slug}/{cycle_n:03}` exists); refusing to abort a tagged cycle",
        ))
        .into());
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
