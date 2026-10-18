//! `umbod next [--explain]` — preview the next topic selection.
//!
//! Pure, read-only preview: reads STATUS, evaluates every topic through
//! the shared [`crate::selection::topic_eligibility`] predicate, ranks
//! the eligible ones via [`crate::selection::select_ranked`], and
//! reports the winner. No STATUS mutation and no auto-flip preview —
//! a `needs-pi-review` topic stays excluded until an explicit `umbod
//! ack` (see the `selection` module docs). With `--explain` the
//! renderer prints the full ranking trace (priority bucket, last-cycle
//! mtime, per-candidate inclusion / exclusion rationale).
//!
//! ## Architecture
//!
//! One [`NextView`] is the single data source for all three output
//! modes: JSON serialises it directly via `serde`, human and LLM
//! faces are derived from [`NextView::to_document`] and passed to
//! [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::path::Path;
use std::time::SystemTime;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::last_cycle_mtime as cycles_last_cycle_mtime;
use crate::selection::topic_eligibility;
use crate::state::{Priority, TopicState};
use crate::topics::{enumerate_topics_lenient, select_next_topic, BrokenTopic, CycleClock, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// NextView — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// Per-candidate row in the ranking trace (surfaced under `--explain`).
///
/// Post-`shared_selection_predicate`: no `state_after_preview` /
/// `fired_flips` fields — there is no preview auto-flip step any more,
/// only the shared read-only [`crate::selection::topic_eligibility`]
/// predicate.
#[derive(Debug, Clone, Serialize)]
pub struct NextCandidateView {
    /// Topic slug.
    pub topic: String,
    /// FSM state as persisted in `STATUS.md` (kebab-case); `"invalid"`
    /// when the topic's `STATUS.md` cannot be read.
    pub state_before: String,
    /// Priority label (`"high"` / `"normal"` / `"low"`); `"unknown"`
    /// when the topic's `STATUS.md` cannot be read.
    pub priority: String,
    /// `true` when no cycle directory exists for this topic yet.
    pub first_cycle: bool,
    /// Reason the candidate was excluded (from
    /// [`crate::selection::Eligibility`]), `null` when eligible.
    pub excluded_reason: Option<String>,
}

/// Complete typed view of a `umbod next` result.
///
/// This is the single source of truth for all three output modes:
/// - `--json` (no `--explain`): serialises only `winner` + `chosen`.
/// - `--json --explain`: serialises all four fields including the
///   `trace` and `ranking` arrays.
/// - `--format human`: [`NextView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`NextView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
pub struct NextView {
    /// Topic slug of the winning candidate, `null` when no topic is
    /// eligible (see [`crate::selection::topic_eligibility`]).
    pub winner: Option<String>,
    /// Alias for `winner` added in the cmd_ux_polish sweep;
    /// both fields are always populated identically.
    pub chosen: Option<String>,
    /// Per-candidate ranking trace; `None` serialises as absent (skipped).
    ///
    /// Present only under `--explain`; `serde` skips the field when `None`
    /// so the no-explain JSON payload stays compact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Vec<NextCandidateView>>,
    /// Alias for `trace` (cmd_ux_polish alias); skipped when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranking: Option<Vec<NextCandidateView>>,
}

impl NextView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        // Document accent is always Active (green): winners are selection-
        // eligible (Active / PiReviewed with no open hard questions) and the
        // green tier signals the PI to proceed. When there is no winner,
        // Active keeps the gutter colour neutral — absence of eligible
        // topics is not an error state.
        let winner_state = TopicState::Active;

        let title = match &self.winner {
            Some(w) => format!("next selection: {w}"),
            None => "next selection: (none — no eligible topics)".to_owned(),
        };

        let mut doc = Document::new(Some(title));
        // Document accent: winner's state hues the gutter bar via Field::State.
        // When there is no winner the accent is still Active (green) because
        // absence of eligible topics is not an error — the gutter stays neutral.
        doc.with_accent(Field::State(winner_state));

        // Under --explain: one section per candidate.
        if let Some(candidates) = &self.trace {
            let trace_items: Vec<String> = candidates
                .iter()
                .map(|c| {
                    let selection = match (&self.winner, &c.excluded_reason) {
                        (Some(w), None) if w == &c.topic => {
                            "selected: yes (priority + tiebreak winner)".to_owned()
                        }
                        (_, None) => {
                            "selected: no (lower priority / newer cycle than winner)".to_owned()
                        }
                        (_, Some(reason)) => format!("excluded: {reason}"),
                    };
                    format!(
                        "{slug} [{state}] priority={prio}  {sel}",
                        slug = c.topic,
                        state = c.state_before,
                        prio = c.priority,
                        sel = selection,
                    )
                })
                .collect();

            doc.push(Block::Section {
                title: "ranking trace".to_owned(),
                blocks: vec![if trace_items.is_empty() {
                    Block::Empty("(no topics)".to_owned())
                } else {
                    Block::List {
                        ordered: false,
                        items: trace_items,
                    }
                }],
                accent: None,
            });
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Internal ranking trace (not serialised)
// ---------------------------------------------------------------------------

/// Per-candidate ranking trace surfaced under `--explain`.
///
/// No `last_cycle_mtime` field: the winner is now computed independently
/// via [`pick_winner`] → [`select_next_topic`] → `selection::select_ranked`
/// (which owns the ranking-key mtime probe internally), so this display
/// row only needs the fields the trace text / JSON actually surfaces.
#[derive(Debug, Clone)]
struct CandidateTrace {
    slug: String,
    /// `TopicState` label, or [`UNREADABLE_STATE`].
    state_before: String,
    /// `Priority` label, or [`UNREADABLE_PRIORITY`].
    priority: String,
    is_first_cycle: bool,
    excluded_reason: Option<String>,
}

/// `state_before` label for a topic whose `STATUS.md` cannot be read.
const UNREADABLE_STATE: &str = "invalid";

/// `priority` label for a topic whose `STATUS.md` cannot be read.
const UNREADABLE_PRIORITY: &str = "unknown";

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run `umbod next` against `project_root`, writing to stdout.
///
/// `explain == true` prints the full ranking trace and per-candidate
/// inclusion / exclusion rationale.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails.
pub fn run_next(
    project_root: &Path,
    explain: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_next_to(project_root, explain, mode, color, &mut stdout)
}

/// Writer-aware implementation of `umbod next`.
///
/// Accepts an explicit [`OutputMode`] and [`ColorConfig`] plus any
/// [`std::io::Write`] sink. This is the single public writer entry
/// point used by integration tests (all three output modes) and by
/// [`run_next`] (stdout path).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` is missing or cannot be listed (a topic whose
///   `STATUS.md` is unreadable is NOT an error: it is listed as
///   excluded, see [`build_broken_trace`]);
/// - writing to `out` fails.
pub fn run_next_to<W: std::io::Write>(
    project_root: &Path,
    explain: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    // EXPLICIT: `.map_err(UmbodError::from)` — a bare `?` here would
    // resolve anyhow's blanket `From<E> for anyhow::Error` and silently
    // preserve the untyped E_INTERNAL/15 fallback. `next` names no
    // topic slug of its own (it selects, not looks up), so the only
    // typed outcome here is whatever `From<TopicsError>` already
    // distinguishes: a missing `__threads__/` maps to NotFound, a
    // permission failure mid-walk maps to IoError. No separate
    // topic-not-found branch is added — there is no named topic to
    // miss.
    let (topics, broken) = enumerate_topics_lenient(project_root).map_err(UmbodError::from)?;

    // A topic with an unreadable STATUS.md is a candidate that is
    // always excluded, never the winner: it only joins the trace.
    let mut traces: Vec<CandidateTrace> = topics.iter().map(build_trace).collect();
    traces.extend(broken.iter().map(build_broken_trace));
    traces.sort_by(|a, b| a.slug.cmp(&b.slug));

    // The winner is computed by the same shared, single-sourced ranking
    // pipeline as [`pick_winner`] below (`selection::select_ranked` via
    // `topics::select_next_topic`) — not re-derived from the trace rows.
    let winner = pick_winner(topics.clone());
    let view = build_next_view(&traces, winner.as_deref(), explain);

    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view).unwrap_or_else(|_| "{}".to_owned()),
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
// Data gathering
// ---------------------------------------------------------------------------

/// Build a [`CandidateTrace`] for `topic` from the shared
/// [`topic_eligibility`] predicate. Purely read-only — no STATUS
/// mutation, no auto-flip preview.
fn build_trace(topic: &Topic) -> CandidateTrace {
    let excluded_reason = topic_eligibility(topic).reason().map(ToOwned::to_owned);

    CandidateTrace {
        slug: topic.slug.clone(),
        state_before: format!("{}", topic.status.state),
        priority: priority_str(topic.status.priority).to_owned(),
        is_first_cycle: topic.is_first_cycle(),
        excluded_reason,
    }
}

/// Build the [`CandidateTrace`] of a topic whose `STATUS.md` cannot be
/// read: always excluded, with the file and the parser's diagnostic as
/// the reason. State and priority are the [`UNREADABLE_STATE`] /
/// [`UNREADABLE_PRIORITY`] labels because there is no parsed value to
/// show.
fn build_broken_trace(broken: &BrokenTopic) -> CandidateTrace {
    CandidateTrace {
        slug: broken.slug.clone(),
        state_before: UNREADABLE_STATE.to_owned(),
        priority: UNREADABLE_PRIORITY.to_owned(),
        is_first_cycle: broken.is_first_cycle(),
        excluded_reason: Some(format!(
            "STATUS.md unreadable ({path}): {error}",
            path = broken.status_path.display(),
            error = broken.error,
        )),
    }
}

/// Adapter feeding the production cycle-mtime probe to
/// [`crate::selection::select_ranked`] (via [`select_next_topic`]).
/// Historically mirrored the now-retired `wake` command's
/// `FsCycleClock` — kept as its own one-line impl here rather than
/// shared, since it is a trivial filesystem-probe adapter, not
/// selection business logic.
struct FsCycleClock;

impl CycleClock for FsCycleClock {
    fn last_cycle_mtime(&self, topic: &Topic) -> Option<SystemTime> {
        cycles_last_cycle_mtime(topic).ok().flatten()
    }
}

/// Determine the winner among `topics` via the single shared selection
/// pipeline ([`crate::selection::select_ranked`], through
/// [`select_next_topic`]).
fn pick_winner(topics: Vec<Topic>) -> Option<String> {
    select_next_topic(topics, &FsCycleClock).map(|t| t.slug)
}

fn priority_str(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}

// ---------------------------------------------------------------------------
// View builder
// ---------------------------------------------------------------------------

/// Build a [`NextView`] from the ranking traces.
///
/// Field names and the presence / absence of `trace` / `ranking` match
/// the legacy `json!{…}` payload exactly so existing JSON contract tests
/// stay green.
fn build_next_view(traces: &[CandidateTrace], winner: Option<&str>, explain: bool) -> NextView {
    let winner_owned = winner.map(ToOwned::to_owned);
    if explain {
        let candidates: Vec<NextCandidateView> = traces
            .iter()
            .map(|t| NextCandidateView {
                topic: t.slug.clone(),
                state_before: t.state_before.clone(),
                priority: t.priority.clone(),
                first_cycle: t.is_first_cycle,
                excluded_reason: t.excluded_reason.clone(),
            })
            .collect();
        // Both `trace` and `ranking` are populated with the same data so
        // both the original field name and the cmd_ux_polish alias work.
        NextView {
            winner: winner_owned.clone(),
            chosen: winner_owned,
            trace: Some(candidates.clone()),
            ranking: Some(candidates),
        }
    } else {
        NextView {
            winner: winner_owned.clone(),
            chosen: winner_owned,
            trace: None,
            ranking: None,
        }
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::error::UmbodError;
    use crate::ux::render::doc::{Block, RETIRED_GLYPHS};

    /// `next.rs`'s `enumerate_topics_lenient` call must map a missing
    /// `__threads__/` to the documented E_NOTFOUND/4, not the generic
    /// E_INTERNAL/15 fallback that a bare `.with_context(...)?` (which
    /// resolves anyhow's blanket `From`) produces today.
    ///
    /// Placed as a unit test (rather than an integration test in
    /// `tests/`) because this leaf's owned test files are
    /// `cmd_show.rs`/`cmd_dashboard.rs`/`cmd_validate.rs`, none of
    /// which cover `umbod next`; `tempfile` is available here the same
    /// way `crate::topics`'s own unit tests already use it.
    #[test]
    fn run_next_threads_root_missing_maps_to_notfound() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut buf: Vec<u8> = Vec::new();
        let err = run_next_to(
            dir.path(),
            false,
            OutputMode::Json,
            &ColorConfig::disabled(),
            &mut buf,
        )
        .expect_err("next must fail when __threads__/ is absent");
        let e = err
            .chain()
            .find_map(|e| e.downcast_ref::<UmbodError>())
            .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"));
        assert!(
            matches!(e, UmbodError::NotFound(_)),
            "expected UmbodError::NotFound, got variant: {e:?}"
        );
        assert_eq!(e.exit_code(), 4, "E_NOTFOUND must exit 4");
    }

    fn minimal_view_winner(winner: &str) -> NextView {
        NextView {
            winner: Some(winner.to_owned()),
            chosen: Some(winner.to_owned()),
            trace: None,
            ranking: None,
        }
    }

    fn minimal_view_no_winner() -> NextView {
        NextView {
            winner: None,
            chosen: None,
            trace: None,
            ranking: None,
        }
    }

    fn view_with_trace(winner: &str) -> NextView {
        NextView {
            winner: Some(winner.to_owned()),
            chosen: Some(winner.to_owned()),
            trace: Some(vec![
                NextCandidateView {
                    topic: winner.to_owned(),
                    state_before: "active".to_owned(),
                    priority: "high".to_owned(),
                    first_cycle: false,
                    excluded_reason: None,
                },
                NextCandidateView {
                    topic: "beta".to_owned(),
                    state_before: "paused".to_owned(),
                    priority: "normal".to_owned(),
                    first_cycle: false,
                    excluded_reason: Some("state paused (run `umbod resume`)".to_owned()),
                },
            ]),
            ranking: None,
        }
    }

    #[test]
    fn to_document_title_contains_winner() {
        let view = minimal_view_winner("alpha");
        let doc = view.to_document();
        assert!(
            doc.title.as_deref().unwrap_or("").contains("alpha"),
            "document title must contain winner slug; got: {:?}",
            doc.title,
        );
    }

    #[test]
    fn to_document_no_winner_title_contains_none() {
        let view = minimal_view_no_winner();
        let doc = view.to_document();
        assert!(
            doc.title.as_deref().unwrap_or("").contains("none"),
            "document title must indicate no winner; got: {:?}",
            doc.title,
        );
    }

    #[test]
    fn to_document_has_state_accent() {
        let view = minimal_view_winner("alpha");
        let doc = view.to_document();
        assert_eq!(
            doc.accent,
            Some(Field::State(TopicState::Active)),
            "document accent must be Field::State(Active)",
        );
    }

    #[test]
    fn to_document_explain_has_trace_section() {
        let view = view_with_trace("alpha");
        let doc = view.to_document();
        let has_trace = doc.blocks.iter().any(|b| {
            matches!(b, Block::Section { title, .. } if title.contains("ranking trace"))
        });
        assert!(has_trace, "explain document must have ranking trace section");
    }

    #[test]
    fn to_document_explain_trace_contains_candidates() {
        let view = view_with_trace("alpha");
        let doc = view.to_document();
        if let Some(Block::Section { blocks, .. }) = doc.blocks.iter().find(|b| {
            matches!(b, Block::Section { title, .. } if title.contains("ranking trace"))
        }) {
            if let Some(Block::List { items, .. }) = blocks.first() {
                assert!(
                    items.iter().any(|i| i.contains("alpha")),
                    "trace must contain winner alpha; items: {items:?}",
                );
                assert!(
                    items.iter().any(|i| i.contains("beta")),
                    "trace must contain beta; items: {items:?}",
                );
            } else {
                panic!("trace section must contain a List block");
            }
        } else {
            panic!("ranking trace section must exist");
        }
    }

    #[test]
    fn to_document_no_retired_glyphs() {
        let view = view_with_trace("alpha");
        let doc = view.to_document();
        let rendered = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        for &g in RETIRED_GLYPHS {
            assert!(
                !rendered.contains(g),
                "retired glyph `{g}` must not appear in human output; got:\n{rendered}",
            );
        }
    }
}
