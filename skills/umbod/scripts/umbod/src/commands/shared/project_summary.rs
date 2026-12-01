//! The one per-project summary shared by every command that reads the
//! cross-project registry (`umbod list` today, `umbod project` next).
//!
//! Owns the registry walk ([`summarize_registry`]), the health taxonomy
//! ([`ProjectHealth`]) and the per-project aggregates ([`ProjectSummary`]),
//! so no command keeps a second registry loop or a second notion of
//! "healthy".
//!
//! ## Why this does not reuse `status::build_row_view`
//!
//! `build_row_view` (`crate::commands::pi::status`) does
//! `count_open(topic).unwrap_or(0)`, silently turning a malformed
//! `QUESTIONS.md` into zero questions. That is acceptable for `status`
//! (existing, locked behaviour), but a cross-project view exists
//! specifically to surface attention across projects — swallowing a parse
//! error into a silent zero would hide exactly the thing a PI is scanning
//! for. So the summary parses each topic's `QUESTIONS.md` itself (once, via
//! [`crate::questions::count_open_and_hard`]) and maps any error to
//! [`ProjectHealth::Unreadable`]. `build_row_view` also validates HANDOFF
//! and reads stall counters — wasted work across every registered project —
//! so the only piece reused from `status` is
//! [`crate::commands::pi::status::compute_age_days`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::commands::pi::status::compute_age_days;
use crate::config::{ProjectEntry, ProjectRegistry};
use crate::questions::count_open_and_hard;
use crate::state::TopicState;
use crate::topics::{enumerate_topics, is_umbod_project};

/// Health of one registered project, as observed at summary time.
///
/// One bad project never aborts a cross-project view: a non-`Ok` entry
/// still gets a row (with `-`-shaped numeric fields — `null` in JSON).
/// Exit stays 0 unless the registry file itself fails to load.
// EXHAUSTIVE: the health taxonomy is a locked design decision (campaign
// Gotchas); a fifth value is a deliberate UX change, not a forward-compat
// extension point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectHealth {
    /// The registry's path resolves, exists, is a genuine umbod
    /// project, and every topic under it parsed cleanly.
    Ok,
    /// The resolved registry path does not exist.
    Missing,
    /// The resolved path exists but has no `__threads__/` (not, or no
    /// longer, an umbod project).
    NotAProject,
    /// `__threads__/` exists but [`enumerate_topics`] or a per-topic
    /// question parse returned an error, or the registered path itself
    /// could not be resolved.
    Unreadable,
}

/// String label for a [`ProjectHealth`] value (kebab-case, mirrors the
/// `Serialize` output — used by the `to_document` builders so the human
/// and LLM renderers never hand-roll a second copy of this mapping).
// EXHAUSTIVE: mirrors `ProjectHealth`'s own closed variant set.
#[must_use]
pub fn health_label(h: ProjectHealth) -> &'static str {
    match h {
        ProjectHealth::Ok => "ok",
        ProjectHealth::Missing => "missing",
        ProjectHealth::NotAProject => "not-a-project",
        ProjectHealth::Unreadable => "unreadable",
    }
}

/// Aggregates for one registered project. The numeric/`by_state` fields
/// are `Option` so an unhealthy project serialises them as JSON `null`.
#[derive(Debug, Clone)]
pub struct ProjectSummary {
    /// This project's observed health.
    pub health: ProjectHealth,
    /// Count of non-closed topics. `None` unless `health` is `Ok`.
    pub open: Option<u64>,
    /// Count of topics that need the PI (see [`needs_you`]). `None`
    /// unless `health` is `Ok`.
    pub needs_you: Option<u64>,
    /// Total open-question count across non-closed topics. `None` unless
    /// `health` is `Ok`.
    pub open_questions: Option<u64>,
    /// Minimum `compute_age_days` over non-closed topics. `None` when
    /// `health` is not `Ok`, or when no topic yields an age.
    pub idle_days: Option<u64>,
    /// Count of topics per stored state (including `closed`). `None`
    /// unless `health` is `Ok`.
    pub by_state: Option<BTreeMap<String, u64>>,
    /// Most urgent effective topic state (see [`rollup`]). `None` for an
    /// unhealthy project and for a healthy project with zero topics.
    pub state: Option<TopicState>,
    /// Human-readable detail for an `Unreadable` project (the underlying
    /// error). Internal to the `to_document` builders.
    pub detail: Option<String>,
}

/// One registry entry together with its [`ProjectSummary`].
#[derive(Debug, Clone)]
pub struct RegisteredSummary {
    /// Registered project name.
    pub name: String,
    /// The entry's path exactly as stored in the registry.
    pub registered_path: PathBuf,
    /// The resolved, absolutized path; `None` when resolution failed
    /// (the summary is then `Unreadable`).
    pub resolved: Option<PathBuf>,
    /// The project's aggregates.
    pub summary: ProjectSummary,
}

// ---------------------------------------------------------------------------
// `needs-you` predicate
// ---------------------------------------------------------------------------

/// Does a topic in `state` (with `open_questions` open questions, hard
/// or soft) need the PI?
///
/// Locked definition (campaign Gotchas): a topic counts once iff its
/// stored state is `needs-pi-review`, `stalled`, or legacy `blocked`,
/// OR it has at least one open question. `paused` and `closed` never
/// count. `closed` topics are filtered out by the caller before this is
/// ever consulted (see [`summarize_project`]), so there is no `Closed`
/// arm here beyond the exhaustive match requiring one.
// EXHAUSTIVE: the FSM's seven states are a closed set (see
// `crate::state::TopicState`); a new state must deliberately update
// this predicate too.
#[must_use]
pub fn needs_you(state: TopicState, open_questions: usize) -> bool {
    match state {
        TopicState::NeedsPiReview | TopicState::Stalled | TopicState::Blocked => true,
        TopicState::Paused | TopicState::Closed => false,
        TopicState::Active | TopicState::PiReviewed => open_questions > 0,
    }
}

// ---------------------------------------------------------------------------
// Per-project summary
// ---------------------------------------------------------------------------

fn unhealthy(health: ProjectHealth, detail: Option<String>) -> ProjectSummary {
    ProjectSummary {
        health,
        open: None,
        needs_you: None,
        open_questions: None,
        idle_days: None,
        by_state: None,
        state: None,
        detail,
    }
}

/// Summarize one registered project's health and topic aggregates from
/// its resolved filesystem `path`. Never fails: every problem becomes a
/// non-`Ok` [`ProjectHealth`].
#[must_use]
pub fn summarize_project(path: &Path, now: SystemTime) -> ProjectSummary {
    if !path.exists() {
        return unhealthy(ProjectHealth::Missing, None);
    }
    if !is_umbod_project(path) {
        return unhealthy(ProjectHealth::NotAProject, None);
    }
    let topics = match enumerate_topics(path) {
        Ok(t) => t,
        Err(e) => return unhealthy(ProjectHealth::Unreadable, Some(e.to_string())),
    };

    let mut open: u64 = 0;
    let mut needs_you_count: u64 = 0;
    let mut open_questions: u64 = 0;
    let mut idle_days: Option<u64> = None;
    let mut by_state: BTreeMap<String, u64> = BTreeMap::new();
    let mut effective: Vec<TopicState> = Vec::with_capacity(topics.len());

    for topic in &topics {
        let state = topic.status.state;
        *by_state.entry(state.to_string()).or_insert(0) += 1;

        // ONE parse of QUESTIONS.md yields both counts.
        let (oq, open_hard) = match count_open_and_hard(topic) {
            Ok(n) => n,
            Err(e) => return unhealthy(ProjectHealth::Unreadable, Some(e.to_string())),
        };

        effective.push(effective_state(state, open_hard));

        if state == TopicState::Closed {
            // Closed topics are excluded from `open`/`needs_you`/
            // `open_questions`/`idle_days` — only `by_state` (above)
            // still counts them.
            continue;
        }

        open += 1;
        // CAST: `oq` is `usize`; widening to `u64` is safe — question
        // counts are small non-negative integers (mirrors
        // `crate::commands::pi::status`'s identical cast).
        open_questions += oq as u64;
        if needs_you(state, oq) {
            needs_you_count += 1;
        }
        if let Some(age) = compute_age_days(topic, now) {
            idle_days = Some(idle_days.map_or(age, |min| min.min(age)));
        }
    }

    ProjectSummary {
        health: ProjectHealth::Ok,
        open: Some(open),
        needs_you: Some(needs_you_count),
        open_questions: Some(open_questions),
        idle_days,
        by_state: Some(by_state),
        state: rollup(effective),
        detail: None,
    }
}

// ---------------------------------------------------------------------------
// Rollup
// ---------------------------------------------------------------------------

/// Urgency rank of a topic state: higher is more urgent. `Blocked` and
/// `Stalled` share the top rank.
///
/// Locked precedence (campaign Gotchas): blocked/stalled > needs-pi-review
/// > active > pi-reviewed > paused > closed.
// EXHAUSTIVE: the FSM's seven states are a closed set; a new state must
// deliberately take a place in the precedence.
const fn rank(state: TopicState) -> u8 {
    match state {
        TopicState::Blocked | TopicState::Stalled => 5,
        TopicState::NeedsPiReview => 4,
        TopicState::Active => 3,
        TopicState::PiReviewed => 2,
        TopicState::Paused => 1,
        TopicState::Closed => 0,
    }
}

/// A topic's effective state: `Blocked` when its stored state is `Active`
/// or `PiReviewed` and it has at least one open HARD question (the derived
/// overlay `show`/`next` render), otherwise the stored state.
///
/// Mirrors `selection::topic_eligibility`: only the two selection-eligible
/// states are overlaid. Soft questions never change the state, so callers
/// pass the open-hard count only.
// EXHAUSTIVE: only these two states are overlaid; every other state keeps
// its stored value, named here so a new state forces a decision.
#[must_use]
pub fn effective_state(stored: TopicState, open_hard: usize) -> TopicState {
    match stored {
        TopicState::Active | TopicState::PiReviewed if open_hard > 0 => TopicState::Blocked,
        TopicState::Active
        | TopicState::PiReviewed
        | TopicState::Blocked
        | TopicState::NeedsPiReview
        | TopicState::Paused
        | TopicState::Stalled
        | TopicState::Closed => stored,
    }
}

/// The most urgent state among `effective` topic states (closed included,
/// so closed wins only when everything is closed); `None` for no topics.
/// On a rank tie the first state met wins, so the result is deterministic
/// in topic enumeration order.
#[must_use]
pub fn rollup(effective: impl IntoIterator<Item = TopicState>) -> Option<TopicState> {
    effective
        .into_iter()
        .reduce(|best, next| if rank(next) > rank(best) { next } else { best })
}

/// Resolve and summarize ONE registry entry. The per-entry step of
/// [`summarize_registry`], also called directly by single-project views
/// so no command re-implements resolution or summarizing.
///
/// An entry whose path cannot be resolved becomes an `Unreadable`
/// summary carrying the error text; it never fails.
#[must_use]
pub(crate) fn summarize_entry(name: &str, entry: &ProjectEntry, now: SystemTime) -> RegisteredSummary {
    let (resolved, summary) = match entry.resolved_path() {
        Ok(p) => {
            let s = summarize_project(&p, now);
            (Some(p), s)
        }
        Err(e) => (None, unhealthy(ProjectHealth::Unreadable, Some(e.to_string()))),
    };
    RegisteredSummary {
        name: name.to_owned(),
        registered_path: entry.path.clone(),
        resolved,
        summary,
    }
}

/// Walk every registry entry (sorted by name) and summarize it with
/// [`summarize_entry`]; one bad entry never aborts the walk.
#[must_use]
pub(crate) fn summarize_registry(registry: &ProjectRegistry, now: SystemTime) -> Vec<RegisteredSummary> {
    registry.list().map(|(name, entry)| summarize_entry(name, entry, now)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- needs_you predicate --------------------------------------------

    #[test]
    fn needs_you_true_for_needs_pi_review_stalled_and_legacy_blocked() {
        assert!(needs_you(TopicState::NeedsPiReview, 0));
        assert!(needs_you(TopicState::Stalled, 0));
        assert!(needs_you(TopicState::Blocked, 0));
    }

    #[test]
    fn needs_you_false_for_paused_and_closed_regardless_of_open_questions() {
        assert!(!needs_you(TopicState::Paused, 5));
        assert!(!needs_you(TopicState::Closed, 5));
    }

    #[test]
    fn needs_you_active_and_pi_reviewed_depend_on_open_questions() {
        assert!(!needs_you(TopicState::Active, 0));
        assert!(needs_you(TopicState::Active, 1));
        assert!(!needs_you(TopicState::PiReviewed, 0));
        assert!(needs_you(TopicState::PiReviewed, 1));
    }

    // --- rollup / effective state ----------------------------------------

    /// G1. Expected winners come from the campaign's locked precedence
    /// (blocked/stalled > needs-pi-review > active > pi-reviewed > paused >
    /// closed), written out pair by pair, never derived from `rank`.
    #[test]
    fn rollup_picks_most_urgent_effective_state() {
        use TopicState::{Active, Blocked, Closed, NeedsPiReview, Paused, PiReviewed, Stalled};
        // (winner, loser): each ADJACENT pair of the precedence chain.
        let pairs = [
            (Blocked, NeedsPiReview),
            (Stalled, NeedsPiReview),
            (NeedsPiReview, Active),
            (Active, PiReviewed),
            (PiReviewed, Paused),
            (Paused, Closed),
        ];
        for (winner, loser) in pairs {
            assert_eq!(rollup([winner, loser]), Some(winner), "{winner} then {loser}");
            assert_eq!(rollup([loser, winner]), Some(winner), "{loser} then {winner}");
        }
        // Blocked and Stalled share the top rank: the first one met wins.
        assert_eq!(rollup([Blocked, Stalled]), Some(Blocked));
        assert_eq!(rollup([Stalled, Blocked]), Some(Stalled));
        // Closed only wins when everything is closed.
        assert_eq!(rollup([Closed, Closed]), Some(Closed));
        // No topics: no state.
        assert_eq!(rollup(std::iter::empty()), None);
    }

    /// Only the two selection-eligible states are overlaid by a hard
    /// question (as in `selection::topic_eligibility`); soft questions are
    /// never passed in, so they cannot change the state.
    #[test]
    fn effective_state_overlays_hard_questions_only_on_selectable_states() {
        use TopicState::{Active, Blocked, Closed, NeedsPiReview, Paused, PiReviewed, Stalled};
        let rows = [
            (Active, 1, Blocked),
            (PiReviewed, 1, Blocked),
            (Active, 0, Active),
            (PiReviewed, 0, PiReviewed),
            (NeedsPiReview, 1, NeedsPiReview),
            (Stalled, 1, Stalled),
            (Paused, 1, Paused),
            (Closed, 1, Closed),
            (Blocked, 0, Blocked),
        ];
        for (stored, hard, want) in rows {
            assert_eq!(effective_state(stored, hard), want, "{stored} with {hard} hard");
        }
    }
}
