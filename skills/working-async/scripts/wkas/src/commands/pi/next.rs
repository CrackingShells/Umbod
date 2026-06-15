//! `wkas next [--explain]` — preview the next-wake topic selection.
//!
//! Pure preview: reads STATUS, applies auto-flip *predicates* (without
//! mutating the FSM), filters to `Active`, ranks, and reports the
//! winner. With `--explain` the renderer prints the full ranking trace
//! (priority bucket, last-cycle mtime, fired auto-flip predicates,
//! per-candidate inclusion / exclusion rationale).

use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::commands::pi::style::{Styler, Tier};
use crate::cycles::last_cycle_mtime as cycles_last_cycle_mtime;
use crate::git_ops::GitSnapshotLoader;
use crate::state::{
    classify_signal, count_open_hard_questions, read_stall_counter, Priority, SignalClass,
    TopicState,
};
use crate::topics::{enumerate_topics, Topic};

// ---------------------------------------------------------------------------
// NextView — single source of truth for the JSON branch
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

/// Complete typed view of a `wkas next` result.
///
/// This is the single source of truth for the JSON output mode:
/// - `--json` (no `--explain`): serialises only `winner` + `chosen`.
/// - `--json --explain`: serialises all four fields including the
///   `trace` and `ranking` arrays.
///
/// Human and LLM output is derived from [`NextView::to_document`].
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

/// Run `wkas next` against `project_root`, writing to stdout.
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
    json_mode: bool,
    no_color: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_next_to(project_root, explain, json_mode, no_color, &mut stdout)
}

/// Same as [`run_next`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_next`]. Additionally returns I/O errors from `out`.
pub fn run_next_to<W: std::io::Write>(
    project_root: &Path,
    explain: bool,
    json_mode: bool,
    no_color: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let repo = Repository::discover(project_root).ok();

    let mut traces: Vec<CandidateTrace> = Vec::with_capacity(topics.len());
    for topic in &topics {
        traces.push(build_trace(topic, repo.as_ref())?);
    }

    // Pick the winner: among traces with no exclusion reason and
    // state_after_preview == Active, sort by `(priority_rank,
    // first_cycle_bump, last_cycle_mtime)` and take the first.
    let winner = pick_winner(&traces);

    if json_mode {
        writeln!(out, "{}", render_next_json(&traces, winner.as_deref(), explain))?;
    } else {
        let styler = Styler::new(no_color);
        let rendered = render_next_human(&traces, winner.as_deref(), explain, &styler);
        write!(out, "{rendered}")?;
    }
    Ok(())
}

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
        TopicState::NeedsPiReview => Some("state needs-pi-review (run `wkas ack`)".to_owned()),
        TopicState::Blocked => Some("state blocked (open questions remain)".to_owned()),
        TopicState::Paused => Some("state paused (run `wkas resume`)".to_owned()),
        TopicState::Stalled => Some("state stalled (run `wkas resume`)".to_owned()),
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

fn render_next_human(
    traces: &[CandidateTrace],
    winner: Option<&str>,
    explain: bool,
    styler: &Styler,
) -> String {
    let mut out = String::new();
    match winner {
        Some(w) => {
            let line = format!("next-wake winner: {w}\n");
            out.push_str(&styler.paint(Tier::Active, &line));
        }
        None => {
            out.push_str(&styler.paint(
                Tier::Warn,
                "next-wake winner: (none — no Active topics after auto-flip preview)\n",
            ));
        }
    }
    if !explain {
        return out;
    }
    out.push_str("\n## ranking trace\n");
    for t in traces {
        let header = format!(
            "- {slug} [{before} → preview {after}] priority={prio}\n",
            slug = t.slug,
            before = t.state_before,
            after = t.state_after_preview,
            prio = priority_str(t.priority),
        );
        out.push_str(&header);
        out.push_str(&format!(
            "    last-cycle-mtime: {}\n",
            t.last_cycle_mtime
                .map_or("(none)".to_owned(), |st| format!("{st:?}")),
        ));
        out.push_str(&format!("    first-cycle: {}\n", t.is_first_cycle));
        if t.fired_flips.is_empty() {
            out.push_str("    auto-flips: (none)\n");
        } else {
            out.push_str(&format!(
                "    auto-flips: {}\n",
                t.fired_flips.join(", "),
            ));
        }
        match (winner, t.excluded_reason.as_deref()) {
            (Some(w), None) if w == t.slug => {
                out.push_str("    selected: yes (priority + tiebreak winner)\n");
            }
            (_, None) => {
                out.push_str("    selected: no (lower priority / newer cycle than winner)\n");
            }
            (_, Some(reason)) => {
                out.push_str(&format!("    excluded: {reason}\n"));
            }
        }
    }
    out
}

/// Build a [`NextView`] from the ranking traces and render it to JSON.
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

fn render_next_json(traces: &[CandidateTrace], winner: Option<&str>, explain: bool) -> String {
    let view = build_next_view(traces, winner, explain);
    serde_json::to_string_pretty(&view).unwrap_or_else(|_| "{}".to_owned())
}
