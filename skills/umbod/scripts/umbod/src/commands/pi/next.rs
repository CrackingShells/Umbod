//! `umbod next [--explain]` — preview the next-wake topic selection.
//!
//! Pure preview: reads STATUS, applies auto-flip *predicates* (without
//! mutating the FSM), filters to `Active`, ranks, and reports the
//! winner. With `--explain` the renderer prints the full ranking trace
//! (priority bucket, last-cycle mtime, fired auto-flip predicates,
//! per-candidate inclusion / exclusion rationale).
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

use anyhow::{Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::last_cycle_mtime as cycles_last_cycle_mtime;
use crate::git_ops::GitSnapshotLoader;
use crate::state::{
    classify_signal, count_open_hard_questions, read_stall_counter, Priority, SignalClass,
    TopicState,
};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// NextView — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// Per-candidate row in the ranking trace (surfaced under `--explain`).
///
/// Field names and ordering match the legacy `json!{…}` payload
/// exactly so the JSON contract stays byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct NextCandidateView {
    /// Topic slug.
    pub topic: String,
    /// FSM state before the preview auto-flip (kebab-case).
    pub state_before: String,
    /// FSM state after applying preview auto-flip predicates (kebab-case).
    pub state_after_preview: String,
    /// Priority label (`"high"` / `"normal"` / `"low"`).
    pub priority: String,
    /// `true` when no cycle directory exists for this topic yet.
    pub first_cycle: bool,
    /// Short human-readable labels for each auto-flip predicate that fired.
    pub fired_flips: Vec<String>,
    /// Reason the candidate was excluded, `null` when eligible.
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
    /// Topic slug of the winning candidate, `null` when no eligible
    /// Active topics remain after the preview auto-flip.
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
        // Document accent is always Active (green): winners are wake-eligible
        // (Active / PiReviewed) and the green tier signals the PI to proceed.
        // When there is no winner, Active keeps the gutter colour neutral —
        // absence of active topics is not an error state.
        let winner_state = TopicState::Active;

        let title = match &self.winner {
            Some(w) => format!("next-wake winner: {w}"),
            None => "next-wake winner: (none — no Active topics after auto-flip preview)"
                .to_owned(),
        };

        let mut doc = Document::new(Some(title));
        // Document accent: winner's state hues the gutter bar via Field::State.
        // When there is no winner the accent is still Active (green) because
        // absence of active topics is not an error — the gutter stays neutral.
        doc.with_accent(Field::State(winner_state));

        // Under --explain: one section per candidate.
        if let Some(candidates) = &self.trace {
            let trace_items: Vec<String> = candidates
                .iter()
                .map(|c| {
                    // Use `→` for preview auto-flip transitions (canon-allowed glyph).
                    let state_line = if c.state_before == c.state_after_preview {
                        c.state_before.clone()
                    } else {
                        format!("{} → preview {}", c.state_before, c.state_after_preview)
                    };
                    let flips = if c.fired_flips.is_empty() {
                        "(none)".to_owned()
                    } else {
                        c.fired_flips.join(", ")
                    };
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
                        "{slug} [{state}] priority={prio}  auto-flips: {flips}  {sel}",
                        slug = c.topic,
                        state = state_line,
                        prio = c.priority,
                        flips = flips,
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
#[derive(Debug, Clone)]
struct CandidateTrace {
    slug: String,
    state_before: TopicState,
    state_after_preview: TopicState,
    priority: Priority,
    last_cycle_mtime: Option<SystemTime>,
    is_first_cycle: bool,
    fired_flips: Vec<String>,
    excluded_reason: Option<String>,
}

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
/// Returns [`anyhow::Error`] when topic enumeration fails. Auto-flip
/// preview tolerates a missing git repository.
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
/// - topic enumeration fails (e.g. `__threads__/` missing);
/// - writing to `out` fails.
pub fn run_next_to<W: std::io::Write>(
    project_root: &Path,
    explain: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let repo = Repository::discover(project_root).ok();

    let mut traces: Vec<CandidateTrace> = Vec::with_capacity(topics.len());
    for topic in &topics {
        traces.push(build_trace(topic, repo.as_ref())?);
    }

    // Pick the winner: among traces with no exclusion reason, sort by
    // `(priority_rank, first_cycle_bump, last_cycle_mtime)` and take
    // the first.
    let winner = pick_winner(&traces);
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

/// Build a [`CandidateTrace`] for `topic`, applying auto-flip predicates
/// without mutating any state.
fn build_trace(topic: &Topic, repo: Option<&Repository>) -> Result<CandidateTrace> {
    let mut state_after = topic.status.state;
    let mut fired_flips: Vec<String> = Vec::new();

    match topic.status.state {
        TopicState::NeedsPiReview => {
            if let Some(repo) = repo {
                let loader = GitSnapshotLoader::new(repo);
                if let Ok(signal) = classify_signal(&topic.root, &topic.slug, &loader) {
                    if signal.is_resolution_shaped() {
                        state_after = TopicState::Active;
                        fired_flips.push(format!(
                            "needs-pi-review→active ({sig})",
                            sig = signal_label(&signal),
                        ));
                    }
                }
            }
        }
        TopicState::Blocked => {
            // Parity with the real wake auto-flip: only *hard* open questions
            // gate the unblock (soft questions are steering notes).
            if count_open_hard_questions(&topic.root).unwrap_or(0) == 0 {
                state_after = TopicState::Active;
                fired_flips.push("blocked→active (no open hard questions)".to_owned());
            }
        }
        TopicState::Active => {
            let counter = read_stall_counter(&topic.root).unwrap_or(0);
            if counter >= topic.status.stall_threshold {
                state_after = TopicState::Stalled;
                fired_flips.push(format!("active→stalled (counter={counter})"));
            }
        }
        // PiReviewed is wake-eligible (consumed at begin-cycle, not at wake),
        // so it is not flipped in the preview — it ranks alongside `active`.
        TopicState::PiReviewed => {}
        // EXPLICIT: terminal / PI-intent states have no auto-flip path.
        TopicState::Stalled | TopicState::Paused | TopicState::Closed => {}
    }

    let excluded_reason = match state_after {
        TopicState::Active | TopicState::PiReviewed => None,
        TopicState::NeedsPiReview => Some("state needs-pi-review (run `umbod ack`)".to_owned()),
        TopicState::Blocked => Some("state blocked (open questions remain)".to_owned()),
        TopicState::Paused => Some("state paused (run `umbod resume`)".to_owned()),
        TopicState::Stalled => Some("state stalled (run `umbod resume`)".to_owned()),
        TopicState::Closed => Some("state closed".to_owned()),
    };

    Ok(CandidateTrace {
        slug: topic.slug.clone(),
        state_before: topic.status.state,
        state_after_preview: state_after,
        priority: topic.status.priority,
        last_cycle_mtime: cycles_last_cycle_mtime(topic).ok().flatten(),
        is_first_cycle: topic.is_first_cycle(),
        fired_flips,
        excluded_reason,
    })
}

/// Determine the winner from `traces` using the same ordering as
/// [`crate::topics::select_next_topic`] but operating on the *previewed*
/// post-auto-flip state.
fn pick_winner(traces: &[CandidateTrace]) -> Option<String> {
    let mut active: Vec<&CandidateTrace> = traces
        .iter()
        .filter(|t| t.excluded_reason.is_none())
        .collect();
    active.sort_by_key(|t| {
        let priority_rank = match t.priority {
            Priority::High => 0u8,
            Priority::Normal => 1u8,
            Priority::Low => 2u8,
        };
        let first_cycle_bump = if t.is_first_cycle { 0u8 } else { 1u8 };
        let mtime = t.last_cycle_mtime.unwrap_or(SystemTime::UNIX_EPOCH);
        (priority_rank, first_cycle_bump, mtime)
    });
    active.first().map(|t| t.slug.clone())
}

fn signal_label(s: &SignalClass) -> &'static str {
    match s {
        SignalClass::QuestionAnswered { .. } => "question-answered",
        SignalClass::IntentRevised => "intent-revised",
        SignalClass::InboxReCycle { .. } => "inbox-re-cycle",
        SignalClass::Ambient => "ambient",
        SignalClass::None => "none",
    }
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
                state_before: format!("{}", t.state_before),
                state_after_preview: format!("{}", t.state_after_preview),
                priority: priority_str(t.priority).to_owned(),
                first_cycle: t.is_first_cycle,
                fired_flips: t.fired_flips.clone(),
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
    use crate::ux::render::doc::Block;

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
                    state_after_preview: "active".to_owned(),
                    priority: "high".to_owned(),
                    first_cycle: false,
                    fired_flips: vec![],
                    excluded_reason: None,
                },
                NextCandidateView {
                    topic: "beta".to_owned(),
                    state_before: "paused".to_owned(),
                    state_after_preview: "paused".to_owned(),
                    priority: "normal".to_owned(),
                    first_cycle: false,
                    fired_flips: vec![],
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
        for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
            assert!(
                !rendered.contains(g),
                "retired glyph `{g}` must not appear in human output; got:\n{rendered}",
            );
        }
    }
}
