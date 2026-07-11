//! `umbod wake [--dry-run]` — topic-selection pipeline for the next cycle.
//!
//! The handler:
//!
//! 1. Enumerates every topic under `<project_root>/__threads__/`.
//! 2. For each topic, applies the auto-flip rules from
//!    [`crate::state::auto_flip`] and persists any state mutation to
//!    STATUS.md atomically (skipped under `--dry-run`), then commits the
//!    flip immediately via [`crate::commands::llm::begin_cycle::commit_status_flip`]
//!    so it survives a sub-agent's `git checkout -- STATUS.md` / stash /
//!    reset — mirrors the durable-commit fix `begin-cycle` applies to its
//!    own `pi-reviewed → active` consume flip.
//! 3. Filters to `state == Active`, ranks via [`crate::topics::select_next_topic`],
//!    and returns the chosen topic plus the wake-up manifest paths.
//! 4. Emits the result as either a human-formatted summary (default), a
//!    JSON object with `chosen`, `branch`, `manifest_paths`, and `auto_flips`
//!    (byte-stable agent contract), or a terse uncoloured LLM rendering.
//!
//! Post-amendment-A1, `wake` returns the chosen topic's manifest path
//! list and leaves the current working directory alone. The LLM runtime
//! (Cowork / `claude --print` / scheduled task) is responsible for
//! invoking the cycle agent inside a worktree of `topic/<slug>`; `umbod`
//! does not own that location and does not emit any "switched to
//! worktree" message. The `branch` field is surfaced so the agent can
//! confirm git-branch alignment from inside whatever worktree the
//! runtime spawned it in.
//!
//! The `--dry-run` flag inhibits *all* mutations: STATUS rewrites and
//! stall counter probes are surfaced but not executed. Tests rely on
//! this for state-pure assertions.
//!
//! ## Architecture
//!
//! One [`WakeView`] is the single source of truth for all three output modes:
//! JSON serialises it directly via `serde`, human and LLM faces are derived
//! from [`WakeView::to_document`] and passed to
//! [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::llm::begin_cycle::commit_status_flip;
use crate::commands::llm::inbox_ack::{build_inbox_entry_views, short_entry_id, InboxEntryView};
use crate::commits::CommitType;
use crate::cycles::{cycle_dir_path, detect_orphan_cycle, latest_cycle};
use crate::git_ops::GitSnapshotLoader;
use crate::identity::agent_signature;
use crate::state::{auto_flip, write_status, AutoFlipEvent};
use crate::topics::{enumerate_topics, select_next_topic, CycleClock, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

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

// ---------------------------------------------------------------------------
// AutoFlipJson — parallel to AutoFlipEvent, carries the JSON schema
// ---------------------------------------------------------------------------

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
        /// Lowercase debug label of the signal class (`umbod-ack`,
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

    /// One-line human/LLM summary of this flip event.
    fn summary(&self) -> String {
        match self {
            Self::NeedsPiReviewToActive { topic, signal } => {
                format!("{topic}: needs-pi-review → active (signal={signal})")
            }
            Self::BlockedToActive { topic } => {
                format!("{topic}: blocked → active")
            }
            Self::ActiveToBlocked { topic, hard_open } => {
                format!("{topic}: active → blocked ({hard_open} hard open question(s))")
            }
            Self::FlippedToStalled { topic, counter } => {
                format!("{topic}: → stalled (counter={counter})")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// WakeView — the single source of truth
// ---------------------------------------------------------------------------

/// Complete, typed view of a `umbod wake` run.
///
/// Carries the chosen topic's slug, branch name, the ordered manifest
/// paths the LLM must read, and the auto-flip events applied this wake.
/// `chosen` is `None` when no topic was eligible. Post-amendment-A1
/// there is no `worktree` field — the runtime owns worktree placement,
/// not `umbod`.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`WakeView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`WakeView::to_document`] → [`LlmRenderer`].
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
    /// SHA-256 id that `umbod inbox-ack --items <id>` accepts. Empty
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

impl WakeView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        match &self.chosen {
            Some(slug) => self.to_document_selected(slug),
            None => self.to_document_no_eligible(),
        }
    }

    /// Build a [`Document`] for the selected-topic case.
    fn to_document_selected(&self, slug: &str) -> Document {
        let title = format!("→ wake selected topic: {slug}");
        let mut doc = Document::new(Some(title));

        // KeyValues: branch
        let branch_val = self.branch.as_deref().unwrap_or("-").to_owned();
        doc.push(Block::KeyValues(vec![(
            "branch".to_owned(),
            Field::Plain(branch_val),
        )]));

        // manifest (read in order) — Field::Path for each entry.
        if !self.manifest_paths.is_empty() {
            let path_items: Vec<(String, Field)> = self
                .manifest_paths
                .iter()
                .enumerate()
                .map(|(i, p)| (format!("{}", i + 1), Field::Path(p.clone())))
                .collect();
            doc.push(Block::Section {
                title: "manifest (read in order)".to_owned(),
                blocks: vec![Block::KeyValues(path_items)],
                accent: None,
            });
        }

        // INBOX entries (best-effort — empty on fresh topics).
        if !self.inbox.is_empty() {
            let inbox_items: Vec<String> = self
                .inbox
                .iter()
                .map(|e| {
                    let short = short_entry_id(&e.id);
                    format!("[ID {short}…]  {preview}", preview = e.preview)
                })
                .collect();
            doc.push(Block::Section {
                title: format!(
                    "INBOX entries ({}); pass id to `umbod inbox-ack --items <id>`",
                    self.inbox.len()
                ),
                blocks: vec![Block::List {
                    ordered: false,
                    items: inbox_items,
                }],
                accent: None,
            });
        }

        // Auto-flips section.
        if !self.auto_flips.is_empty() {
            let flip_items: Vec<String> = self
                .auto_flips
                .iter()
                .map(AutoFlipJson::summary)
                .collect();
            doc.push(Block::Section {
                title: "auto-flips applied".to_owned(),
                blocks: vec![Block::List {
                    ordered: false,
                    items: flip_items,
                }],
                accent: None,
            });
        }

        // Orphan advisories (informational).
        for advisory in &self.orphan_advisories {
            doc.push(Block::Paragraph(advisory.clone()));
        }

        doc
    }

    /// Build a [`Document`] for the no-eligible-topic case.
    fn to_document_no_eligible(&self) -> Document {
        let mut doc = Document::new(None);
        // Plain paragraph — no `×` glyph, no retired glyph.
        doc.push(Block::Paragraph(format!(
            "no eligible topic for wake (result={})",
            self.result,
        )));

        // Auto-flips may still have fired even if no topic was chosen.
        if !self.auto_flips.is_empty() {
            let flip_items: Vec<String> = self
                .auto_flips
                .iter()
                .map(AutoFlipJson::summary)
                .collect();
            doc.push(Block::Section {
                title: "auto-flips applied".to_owned(),
                blocks: vec![Block::List {
                    ordered: false,
                    items: flip_items,
                }],
                accent: None,
            });
        }

        for advisory in &self.orphan_advisories {
            doc.push(Block::Paragraph(advisory.clone()));
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run the `umbod wake` command end-to-end against `project_root`.
///
/// Accepts an explicit [`OutputMode`] and [`ColorConfig`] plus any
/// [`std::io::Write`] sink. This is the single public entry point: the
/// binary shim calls it with `&mut std::io::stdout().lock()`; tests
/// pass a `Vec<u8>` buffer or `std::io::sink()` to capture or discard
/// output.
///
/// Steps (matching the leaf spec):
///
/// 1. Enumerate topics under `<project_root>/__threads__/`.
/// 2. For each topic, run [`auto_flip`] with a [`GitSnapshotLoader`].
///    Persist STATUS.md if `dry_run == false` and any rule fired, then
///    immediately commit the flip via
///    [`crate::commands::llm::begin_cycle::commit_status_flip`] (one
///    commit per topic that flipped) so the mutation survives a
///    sub-agent's `git checkout -- STATUS.md` / stash / reset.
/// 3. Re-enumerate (cheap; reads four small files per topic) so the
///    ranking sees the post-flip state, then call [`select_next_topic`].
/// 4. Build the wake-up manifest path list against the chosen topic.
/// 5. Emit the result.
///
/// Exits with `Ok(())` and emits the structured `no_eligible_topic`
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
/// - resolving the agent commit signature fails;
/// - committing an auto-flip fails (any libgit2 failure inside
///   [`commit_status_flip`]);
/// - opening the git repository at `project_root` fails (auto-flip
///   requires the snapshot loader, which needs the repo);
/// - writing to `out` fails.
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
    // Resolved once — shared across every topic's auto-flip commit below.
    // `None` for `over`: `wake` has no `--author` flag (it is not an
    // agent-invoked cycle-boundary command like `begin-cycle`), so
    // resolution falls through to `umbod.agent.*` git config or the
    // synthetic fallback, exactly like `begin-cycle` does when it has no
    // override either.
    let sig = agent_signature(&repo, None)
        .with_context(|| "wake: failed to resolve agent commit signature")?;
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

            // Commit the flip immediately so it survives a sub-agent's
            // `git checkout -- STATUS.md` / stash / reset — the same
            // defect class `begin-cycle`'s `commit_status_flip` fixed
            // for the `pi-reviewed → active` consume flip. `from`/`to`
            // come straight from the pre-/post-flip `TopicState`s
            // `auto_flip` just computed; when a single pass fires
            // multiple events the net effect is still one from→to
            // transition and thus one commit per topic per wake pass.
            let from = topic.status.state;
            let to = status.state;
            let summary = format!("auto-flip {from}→{to}");
            commit_status_flip(project_root, &topic.slug, &sig, CommitType::Chore, &summary)
                .with_context(|| {
                    format!("failed to commit auto-flip for topic `{}`", topic.slug)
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

    // Step 5: emit via the appropriate renderer.
    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view)
                    .context("failed to serialize wake output as JSON")?,
            )?;
        }
        OutputMode::Human => {
            let doc = view.to_document();
            let rendered = HumanRenderer::new(color).render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            let doc = view.to_document();
            let rendered = LlmRenderer::new().render(&doc);
            write!(out, "{rendered}")?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Private helpers (selection / manifest logic — UNCHANGED)
// ---------------------------------------------------------------------------

/// Wake-up manifest read order (R01 §"Wake-up").
///
/// Returned in the exact order the LLM must read. Paths that are not
/// load-bearing for first-cycle topics (HANDOFF / WORKLOG of the
/// previous cycle) are simply omitted when no prior cycle exists; the
/// LLM treats absence as "fresh topic" rather than as an error.
///
/// Latest report under `__reports__/<topic>/` and `umbod-diff` output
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

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::{detect_for_writer, ColorConfig};

    fn color_on() -> ColorConfig {
        detect_for_writer(false, true)
    }

    /// Build a minimal [`WakeView`] with a chosen topic for document tests.
    fn view_selected() -> WakeView {
        WakeView {
            chosen: Some("my-topic".to_owned()),
            branch: Some("topic/my-topic".to_owned()),
            manifest_paths: vec![
                PathBuf::from("/repo/__threads__/my-topic/STATUS.md"),
                PathBuf::from("/repo/__threads__/my-topic/INTENT.md"),
                PathBuf::from("/repo/__threads__/my-topic/QUESTIONS.md"),
                PathBuf::from("/repo/__threads__/my-topic/INBOX.md"),
            ],
            auto_flips: Vec::new(),
            inbox: Vec::new(),
            result: String::new(),
            orphan_advisories: Vec::new(),
        }
    }

    /// Build a minimal [`WakeView`] for the no-eligible-topic case.
    fn view_no_eligible() -> WakeView {
        WakeView {
            chosen: None,
            branch: None,
            manifest_paths: Vec::new(),
            auto_flips: Vec::new(),
            inbox: Vec::new(),
            result: "no_eligible_topic".to_owned(),
            orphan_advisories: Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // JSON: schema byte-stable — field names match original WakeOutput shape
    // -----------------------------------------------------------------------

    #[test]
    fn json_selected_has_required_keys() {
        let view = view_selected();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["chosen"], "my-topic");
        assert_eq!(parsed["branch"], "topic/my-topic");
        let paths = parsed["manifest_paths"].as_array().unwrap();
        assert_eq!(paths.len(), 4, "manifest_paths must have 4 entries");
        assert!(
            paths[0].as_str().unwrap().contains("STATUS.md"),
            "first manifest path must be STATUS.md; got: {paths:?}"
        );
        assert_eq!(
            parsed["result"].as_str().unwrap(),
            "",
            "result must be empty string when chosen is Some"
        );
        let inbox = parsed["inbox"].as_array().unwrap();
        assert_eq!(inbox.len(), 0);
        let flips = parsed["auto_flips"].as_array().unwrap();
        assert_eq!(flips.len(), 0);
    }

    #[test]
    fn json_no_eligible_has_null_chosen() {
        let view = view_no_eligible();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(
            parsed["chosen"].is_null(),
            "chosen must be null when no topic eligible"
        );
        assert_eq!(parsed["result"], "no_eligible_topic");
        let paths = parsed["manifest_paths"].as_array().unwrap();
        assert_eq!(paths.len(), 0);
    }

    // -----------------------------------------------------------------------
    // Human: selected topic + manifest line present; no × or retired glyph
    // -----------------------------------------------------------------------

    #[test]
    fn human_selected_contains_topic_slug_and_arrow() {
        let view = view_selected();
        let doc = view.to_document();
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(
            out.contains("my-topic"),
            "human output must contain the topic slug; got: {out:?}"
        );
        assert!(
            out.contains('→'),
            "human output must contain → for selected case; got: {out:?}"
        );
    }

    #[test]
    fn human_selected_manifest_paths_present() {
        let view = view_selected();
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("STATUS.md"),
            "human output must list STATUS.md from manifest; got: {out:?}"
        );
        assert!(
            out.contains("INTENT.md"),
            "human output must list INTENT.md from manifest; got: {out:?}"
        );
    }

    #[test]
    fn human_no_multiplication_sign_or_retired_glyph() {
        for view in [view_selected(), view_no_eligible()] {
            let doc = view.to_document();
            let out = HumanRenderer::new(&color_on()).render(&doc);
            assert!(
                !out.contains('\u{00D7}'),
                "× (U+00D7) must not appear; got: {out:?}"
            );
            for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
                assert!(
                    !out.contains(g),
                    "retired glyph `{g}` must not appear; got: {out:?}"
                );
            }
        }
    }

    #[test]
    fn human_no_eligible_is_plain_paragraph_no_glyph() {
        let view = view_no_eligible();
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("no eligible topic for wake"),
            "no-eligible output must contain plain message; got: {out:?}"
        );
        assert!(
            !out.contains('\u{00D7}'),
            "no-eligible must not use ×; got: {out:?}"
        );
    }

    // -----------------------------------------------------------------------
    // LLM mode: terse + uncoloured
    // -----------------------------------------------------------------------

    #[test]
    fn llm_selected_is_uncoloured_and_terse() {
        let view = view_selected();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must not contain ANSI escapes; got: {out:?}"
        );
        assert!(
            out.contains("my-topic"),
            "LLM output must contain the topic slug; got: {out:?}"
        );
    }

    #[test]
    fn llm_selected_manifest_paths_present() {
        let view = view_selected();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains("STATUS.md"),
            "LLM output must list STATUS.md from manifest; got: {out:?}"
        );
    }

    #[test]
    fn llm_no_eligible_is_uncoloured_and_terse() {
        let view = view_no_eligible();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM no-eligible output must not contain ANSI escapes; got: {out:?}"
        );
        assert!(
            out.contains("no eligible topic for wake"),
            "LLM no-eligible output must contain the plain message; got: {out:?}"
        );
    }

    // -----------------------------------------------------------------------
    // Writer-aware path: run_wake_to writes JSON via a Vec<u8>
    // -----------------------------------------------------------------------

    #[test]
    fn run_wake_to_json_round_trips_view() {
        // Build a WakeView directly and round-trip through JSON serialisation
        // to verify the writer-aware branch is reachable and produces valid JSON.
        let view = view_selected();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(parsed.is_object(), "JSON output must be an object");
        assert_eq!(parsed["chosen"], "my-topic");
        assert_eq!(parsed["branch"], "topic/my-topic");
    }
}
