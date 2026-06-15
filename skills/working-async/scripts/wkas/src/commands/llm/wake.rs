//! `wkas wake [--dry-run]` — topic-selection pipeline for the next cycle.
//!
//! The handler:
//!
//! 1. Enumerates every topic under `<project_root>/__threads__/`.
//! 2. For each topic, applies the auto-flip rules from
//!    [`crate::state::auto_flip`] and persists any state mutation to
//!    STATUS.md atomically (skipped under `--dry-run`).
//! 3. Filters to `state == Active`, ranks via [`crate::topics::select_next_topic`],
//!    and returns the chosen topic plus the wake-up manifest paths.
//! 4. Prints the result as either a human-formatted summary (default) or
//!    a JSON object with `chosen`, `branch`, `manifest_paths`, and
//!    `auto_flips`.
//!
//! Post-amendment-A1, `wake` returns the chosen topic's manifest path
//! list and leaves the current working directory alone. The LLM runtime
//! (Cowork / `claude --print` / scheduled task) is responsible for
//! invoking the cycle agent inside a worktree of `topic/<slug>`; `wkas`
//! does not own that location and does not emit any "switched to
//! worktree" message. The `branch` field is surfaced so the agent can
//! confirm git-branch alignment from inside whatever worktree the
//! runtime spawned it in.
//!
//! The `--dry-run` flag inhibits *all* mutations: STATUS rewrites and
//! stall counter probes are surfaced but not executed. Tests rely on
//! this for state-pure assertions.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::llm::inbox_ack::{build_inbox_entry_views, InboxEntryView};
use crate::cycles::{cycle_dir_path, detect_orphan_cycle, latest_cycle};
use crate::git_ops::GitSnapshotLoader;
use crate::state::{auto_flip, write_status, AutoFlipEvent};
use crate::topics::{enumerate_topics, select_next_topic, CycleClock, Topic};
use crate::ux::color::ColorConfig;

/// Concrete [`CycleClock`] backed by [`crate::cycles::last_cycle_mtime`].
///
/// Mirrors the rationale on [`CycleClock`]: `wake` needs the production
/// cycle-mtime probe, while tests pass deterministic stubs. The only
/// state is a unit struct so the type is `Copy` and trivially safe to
/// pass as `&dyn CycleClock`.
struct FsCycleClock;

impl CycleClock for FsCycleClock {
    fn last_cycle_mtime(&self, topic: &Topic) -> Option<std::time::SystemTime> {
        // Best-effort: any I/O failure becomes `None` (treated as
        // "ancient" by the ranking pipeline). The ranking key folds
        // `None` into `UNIX_EPOCH`, so a transient FS hiccup biases the
        // topic younger but never panics or aborts wake.
        crate::cycles::last_cycle_mtime(topic).ok().flatten()
    }
}

/// JSON-serialisable view of one auto-flip event.
///
/// Mirrors [`AutoFlipEvent`] field-for-field but with kebab-case
/// variant tags so the JSON output matches the design plan's schema
/// vocabulary verbatim.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
// EXHAUSTIVE: parallel to [`AutoFlipEvent`]; new variants there require
// a matching variant here. Keeping the two enums in lock-step is a
// deliberate maintenance signal, not a forward-compat hook.
pub enum AutoFlipJson {
    /// `needs-pi-review → active` triggered by a resolution-shaped signal.
    NeedsPiReviewToActive {
        /// Topic slug whose state flipped.
        topic: String,
        /// Lowercase debug label of the signal class (`wkas-ack`,
        /// `intent-revised`, …) for human readability.
        signal: String,
    },
    /// `blocked → active` triggered by zero hard open questions.
    BlockedToActive {
        /// Topic slug whose state flipped.
        topic: String,
    },
    /// `active → blocked` triggered by at least one hard open question
    /// in the topic's `QUESTIONS.md`. Soft open questions are excluded
    /// from this predicate.
    ActiveToBlocked {
        /// Topic slug whose state flipped.
        topic: String,
        /// Number of hard open questions that triggered the flip.
        hard_open: u32,
    },
    /// Stall counter reached the threshold; topic flipped to `stalled`.
    FlippedToStalled {
        /// Topic slug whose state flipped.
        topic: String,
        /// Counter value at the moment of the flip.
        counter: u32,
    },
}

impl AutoFlipJson {
    fn from_event(slug: &str, ev: &AutoFlipEvent) -> Self {
        match ev {
            AutoFlipEvent::NeedsPiReviewToActive { signal } => Self::NeedsPiReviewToActive {
                topic: slug.to_owned(),
                // BORROW: `format!` produces an owned String; the
                // borrow of `signal` is short-lived for one Debug call.
                signal: format!("{signal:?}"),
            },
            AutoFlipEvent::BlockedToActive => Self::BlockedToActive {
                topic: slug.to_owned(),
            },
            AutoFlipEvent::ActiveToBlocked { hard_open } => Self::ActiveToBlocked {
                topic: slug.to_owned(),
                hard_open: *hard_open,
            },
            AutoFlipEvent::FlippedToStalled { counter } => Self::FlippedToStalled {
                topic: slug.to_owned(),
                counter: *counter,
            },
        }
    }
}

/// JSON-serialisable view of a `wkas wake` run.
///
/// Carries the chosen topic's slug, branch name, the ordered manifest
/// paths the LLM must read, and the auto-flip events applied this wake.
/// `chosen` is `None` when no topic was eligible. Post-amendment-A1
/// there is no `worktree` field — the runtime owns worktree placement,
/// not `wkas`.
///
/// Field names and ordering match the previous [`WakeOutput`] shape so
/// the JSON contract is byte-stable for any existing consumer.
#[derive(Debug, Clone, Serialize)]
pub struct WakeView {
    /// Slug of the selected topic, or `None` when no topic was eligible.
    pub chosen: Option<String>,
    /// `topic/<slug>` branch name. `None` when `chosen` is `None`.
    /// The LLM agent uses this to confirm git-branch alignment from
    /// inside whatever worktree the runtime spawned it in.
    pub branch: Option<String>,
    /// Ordered list of manifest paths the LLM must read on wake-up. See
    /// [`build_manifest_paths`] for the exact order.
    pub manifest_paths: Vec<PathBuf>,
    /// Auto-flip events recorded across all topics this wake (not just
    /// the chosen topic). The PI sees every state mutation surfaced.
    pub auto_flips: Vec<AutoFlipJson>,
    /// Current INBOX entries for the chosen topic, each carrying the
    /// SHA-256 id that `wkas inbox-ack --items <id>` accepts. Empty
    /// when `chosen` is `None` or when INBOX is empty.
    ///
    /// Sourced via [`build_inbox_entry_views`] so the ids are
    /// byte-equal to what `inbox-ack` will verify.
    pub inbox: Vec<InboxEntryView>,
    /// Diagnostic for the empty-result case. Set to
    /// `"no_eligible_topic"` when `chosen` is `None`; empty otherwise.
    pub result: String,
    /// One advisory line per topic whose latest on-disk cycle lacks its
    /// `cycle/<slug>/<NNN>` tag (orphan cycle dir from an interrupted
    /// `finish-cycle`). Empty when no topic has an orphan. Surfaced
    /// here — rather than as a pre-commit hook rejection — because the
    /// hook used to fight legitimate mid-cycle commits.
    pub orphan_advisories: Vec<String>,
}

/// Backward-compat alias: integration tests import this name.
pub type WakeOutput = WakeView;

/// Run the `wkas wake` command end-to-end against `project_root`.
///
/// Returns the chosen topic's manifest paths; the runtime owns the
/// current working directory and is responsible for invoking the cycle
/// agent inside a worktree of `topic/<slug>`. `wake` itself does not
/// `chdir`, fork a worktree, or emit a worktree path.
///
/// Steps (matching the leaf spec):
///
/// 1. Enumerate topics under `<project_root>/__threads__/`.
/// 2. For each topic, run [`auto_flip`] with a [`GitSnapshotLoader`].
///    Persist STATUS.md if `dry_run == false` and any rule fired.
/// 3. Re-enumerate (cheap; reads four small files per topic) so the
///    ranking sees the post-flip state, then call [`select_next_topic`].
/// 4. Build the wake-up manifest path list against the chosen topic.
/// 5. Print the result.
///
/// Exits with `Ok(())` and prints the structured `no_eligible_topic`
/// result when no topic survives ranking — the binary harness maps
/// that to a non-zero exit code via the `result` field.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `project_root` lacks `__threads__/` (propagated from
///   [`enumerate_topics`]);
/// - any topic's STATUS.md fails to parse;
/// - `auto_flip` fails (snapshot load, I/O reading PI files);
/// - STATUS write-back fails;
/// - opening the git repository at `project_root` fails (auto-flip
///   requires the snapshot loader, which needs the repo).
// Exposed as `pub` for integration tests that call it via the lib crate;
// the binary shim calls `run_wake_to` directly (stdout path).
#[allow(dead_code)]
pub fn run_wake(project_root: &Path, dry_run: bool, json: bool) -> Result<()> {
    let mode = if json {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let color = ColorConfig::disabled();
    let mut stdout = std::io::stdout();
    run_wake_to(project_root, dry_run, mode, &color, &mut stdout)
}

/// Writer-aware implementation of `wkas wake`.
///
/// Same as [`run_wake`] but accepts an explicit [`OutputMode`],
/// [`ColorConfig`], and output writer. This is the primary entry point
/// for the binary shim and for tests that need to control the output
/// mode or capture output without spawning a subprocess.
///
/// # Errors
///
/// See [`run_wake`]. Additionally returns I/O errors from `out`.
pub fn run_wake_to<W: std::io::Write>(
    project_root: &Path,
    dry_run: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    // Step 1: enumerate.
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;

    // Step 2: apply auto-flips. We collect events per-topic and persist
    // STATUS only when (a) `--dry-run` was not set and (b) at least one
    // rule fired. The snapshot loader reads from `repo`; topics with no
    // prior cycle short-circuit inside `classify_signal` to
    // `SignalClass::None`.
    let loader = GitSnapshotLoader::new(&repo);
    let mut all_events: Vec<AutoFlipJson> = Vec::new();
    for topic in &topics {
        let mut status = topic.status.clone();
        let events = auto_flip(&topic.root, &mut status, &loader)
            .with_context(|| format!("auto-flip failed for topic `{}`", topic.slug))?;
        if !events.is_empty() && !dry_run {
            // BORROW: `body` is read each pass via `parse_status` because
            // the in-memory `Topic` only carries the parsed frontmatter.
            // Re-reading is cheap (one ~KiB file per topic) and keeps the
            // body byte-for-byte stable through write-back.
            let (_existing_fm, body) = crate::state::parse_status(&topic.status_path)
                .with_context(|| {
                    format!(
                        "failed to re-read STATUS for topic `{}` before write-back",
                        topic.slug
                    )
                })?;
            write_status(&topic.status_path, &status, &body).with_context(|| {
                format!(
                    "failed to write back STATUS for topic `{}`",
                    topic.slug
                )
            })?;
        }
        for ev in &events {
            all_events.push(AutoFlipJson::from_event(&topic.slug, ev));
        }
    }

    // Step 3: re-enumerate so ranking sees the post-flip state. This
    // re-reads STATUS.md from disk; under `--dry-run` we just re-use
    // the original topics list (the auto-flip mutations were not
    // persisted, so the on-disk view is unchanged).
    let post_flip = if dry_run {
        topics
    } else {
        enumerate_topics(project_root).with_context(|| {
            format!(
                "failed to re-enumerate topics after auto-flip under `{}`",
                project_root.display()
            )
        })?
    };

    // Compute the orphan advisories before consuming `post_flip` into
    // ranking. Each fired predicate produces one human-readable line
    // pointing the LLM at the recovery path. This is the *relocation*
    // of the pre-commit hook's old orphan-cycle rejection: detection
    // still happens here on `wake`, but the hook no longer blocks the
    // legitimate mid-cycle commit shape.
    let orphan_advisories = wake_orphan_advisory(&post_flip, &repo);

    let chosen = select_next_topic(post_flip, &FsCycleClock);

    // Step 4: build manifest paths and INBOX views against the chosen
    // topic. INBOX-read failures degrade to an empty list rather than a
    // hard error — `wake` runs even when INBOX is missing (fresh
    // topic), and surfacing ids is best-effort relative to picking a
    // topic.
    let view = match chosen {
        Some(t) => {
            let manifest_paths = build_manifest_paths(&t)?;
            let inbox = read_inbox_entry_views(&t);
            WakeView {
                chosen: Some(t.slug.clone()),
                branch: Some(format!("topic/{slug}", slug = t.slug)),
                manifest_paths,
                auto_flips: all_events,
                inbox,
                result: String::new(),
                orphan_advisories,
            }
        }
        None => WakeView {
            chosen: None,
            branch: None,
            manifest_paths: Vec::new(),
            auto_flips: all_events,
            inbox: Vec::new(),
            result: "no_eligible_topic".to_owned(),
            orphan_advisories,
        },
    };

    // Step 5: emit.
    if matches!(mode, OutputMode::Json) {
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&view)
                .context("failed to serialize wake output as JSON")?,
        )?;
    } else {
        // Human (and LLM until step 2 wires the renderers).
        let mut human_out = String::new();
        format_human(&view, &mut human_out);
        write!(out, "{human_out}")?;
    }
    Ok(())
}

/// Wake-up manifest read order (R01 §"Wake-up").
///
/// Returned in the exact order the LLM must read. Paths that are not
/// load-bearing for first-cycle topics (HANDOFF / WORKLOG of the
/// previous cycle) are simply omitted when no prior cycle exists; the
/// LLM treats absence as "fresh topic" rather than as an error.
///
/// Latest report under `__reports__/<topic>/` and `wkas-diff` output
/// are not paths — they are computed artifacts surfaced by the LLM
/// after reading the manifest. We document them in the human output
/// instead of polluting the path list with synthetic entries.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when [`latest_cycle`] fails (I/O reading
/// the topic's `cycles/` directory). A *missing* `cycles/` directory
/// is not an error — it means "first-cycle topic" and the previous
/// cycle's HANDOFF / WORKLOG entries are simply absent from the list.
fn build_manifest_paths(topic: &Topic) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = Vec::with_capacity(8);
    out.push(topic.status_path.clone());
    out.push(topic.intent_path.clone());
    out.push(topic.questions_path.clone());
    out.push(topic.inbox_path.clone());
    if let Some(latest) = latest_cycle(topic)
        .with_context(|| format!("failed to probe cycles dir for topic `{}`", topic.slug))?
    {
        let prior = cycle_dir_path(topic, latest);
        out.push(prior.join("HANDOFF.md"));
        out.push(prior.join("WORKLOG.md"));
    }
    Ok(out)
}

/// Read `topic.inbox_path` and return the [`InboxEntryView`] list.
///
/// Best-effort: any I/O failure (missing file, transient FS error)
/// degrades to an empty list. `wake` must keep producing a usable
/// manifest even when INBOX is absent (fresh topic) or unreadable.
fn read_inbox_entry_views(topic: &Topic) -> Vec<InboxEntryView> {
    // BORROW: `inbox_text` is owned; the views borrow nothing back.
    let inbox_text = fs::read_to_string(&topic.inbox_path).unwrap_or_default();
    build_inbox_entry_views(&inbox_text)
}

/// Build the one-line orphan-cycle advisories for `wake`'s output.
///
/// For each topic, calls [`detect_orphan_cycle`]. When the predicate
/// fires, emits a single line of the form
/// `note: <slug> has an open cycle-NNN dir from a prior unsealed cycle;
/// recover with begin-cycle --resume or --abort-prior`.
///
/// Best-effort: any libgit2 / I/O failure inside `detect_orphan_cycle`
/// degrades to skipping that topic rather than failing `wake`. The
/// orphan check is informational — `wake` must keep producing a usable
/// manifest even if one topic's tag namespace cannot be enumerated.
///
/// The output is the relocated descendant of the pre-commit hook's old
/// `check_orphan_cycles` rejection. The shape gate (the hook) no longer
/// fights the structural mid-cycle state; recovery flow surfaces here.
fn wake_orphan_advisory(topics: &[Topic], repo: &Repository) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in topics {
        // BORROW: `detect_orphan_cycle` takes `&Topic` / `&Repository`;
        // no clone needed. Failures degrade to skip — see fn doc.
        if let Ok(Some(n)) = detect_orphan_cycle(t, repo) {
            out.push(format!(
                "note: {slug} has an open cycle-{n:03} dir from a prior unsealed cycle; \
                 recover with begin-cycle --resume or --abort-prior",
                slug = t.slug,
            ));
        }
    }
    out
}

/// Format the wake result as human-readable text into `buf`.
///
/// Used by the human and LLM (fallback until step 2) render branches.
/// Does not use bare `println!` — all output is pushed into `buf`.
fn format_human(view: &WakeView, buf: &mut String) {
    use std::fmt::Write as _;
    if let Some(slug) = view.chosen.as_ref() {
        let _ = writeln!(buf, "→ wake selected topic: {slug}");
        if let Some(branch) = view.branch.as_ref() {
            let _ = writeln!(buf, "  branch: {branch}");
        }
        if !view.manifest_paths.is_empty() {
            let _ = writeln!(buf, "  manifest (read in order):");
            for p in &view.manifest_paths {
                let _ = writeln!(buf, "    - {}", p.display());
            }
        }
        if !view.inbox.is_empty() {
            let _ = writeln!(
                buf,
                "  INBOX entries (pass id to `wkas inbox-ack --items <id>`):"
            );
            for entry in &view.inbox {
                let short = crate::commands::llm::inbox_ack::short_entry_id(&entry.id);
                let _ = writeln!(
                    buf,
                    "    - [ID {short}…]  {preview}",
                    preview = entry.preview,
                );
            }
        }
    } else {
        let _ = writeln!(buf, "no eligible topic for wake (result={})", view.result);
    }
    if !view.auto_flips.is_empty() {
        let _ = writeln!(buf, "  auto-flips applied:");
        for ev in &view.auto_flips {
            // BORROW: serde_json::to_string borrows ev for one call;
            // failures here are surfaced as a fallback Debug print so
            // the human path never errors out on display alone.
            match serde_json::to_string(ev) {
                Ok(s) => {
                    let _ = writeln!(buf, "    - {s}");
                }
                Err(_) => {
                    let _ = writeln!(buf, "    - {ev:?}");
                }
            }
        }
    }
    for advisory in &view.orphan_advisories {
        let _ = writeln!(buf, "{advisory}");
    }
}

/// Report a wake failure as a structured `Err` rather than the success
/// `result: "no_eligible_topic"` form. Reserved for protocol-violation
/// scenarios that callers must surface as exit-code-1.
///
/// Currently unused by [`run_wake`] but kept here so future leaf
/// extensions (e.g. forced-failure flags) can attach to this entry
/// point without re-deriving the message format.
///
/// # Errors
///
/// Always returns [`anyhow::Error`].
#[allow(dead_code)]
pub fn fail_wake(reason: &str) -> Result<()> {
    Err(anyhow!("wkas wake failed: {reason}"))
}
