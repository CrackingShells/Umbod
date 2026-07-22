//! Shared read-only topic-selection predicate.
//!
//! Single source of truth for "is this topic eligible for the next
//! cycle, and if not, why". Consumed by [`crate::topics::select_next_topic`]
//! (the ranking pipeline used by topic selection) and by
//! [`crate::commands::pi::next`] (the read-only `umbod next` preview +
//! trace). Before this module existed the eligibility/flip logic was
//! triplicated across the (now-retired) state-machine auto-flip engine,
//! `commands::pi::next`, and `commands::pi::status`; this module is the
//! one place `topics` and `next` compute it going forward. The
//! state-machine auto-flip engine and its `status`-side preview have
//! since been retired (see the `retire_wake_autoflip` roadmap leaf).
//!
//! This module is intentionally pure and read-only: no STATUS
//! mutation, no git access, no auto-flip application. In particular the
//! legacy `needs-pi-review → active` "resolution-shaped signal"
//! reactivation ([`crate::state::classify_signal`] /
//! [`crate::state::SignalClass::is_resolution_shaped`]) is deliberately
//! NOT reproduced here — a `needs-pi-review` topic stays excluded from
//! selection until the PI runs an explicit `umbod ack`.

use crate::state::{self, TopicState};
use crate::topics::{rank_key, CycleClock, Topic};

// ---------------------------------------------------------------------------
// Eligibility
// ---------------------------------------------------------------------------

/// Outcome of evaluating [`topic_eligibility`] for one topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eligibility {
    /// The topic may be picked for the next cycle.
    Eligible,
    /// The topic is excluded, carrying a short PI-facing reason.
    Excluded(String),
}

impl Eligibility {
    /// `true` iff this is the [`Eligibility::Eligible`] variant.
    #[must_use]
    pub const fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible)
    }

    /// The exclusion reason, or `None` when eligible.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Eligible => None,
            Self::Excluded(reason) => Some(reason),
        }
    }
}

/// Evaluate the single shared eligibility predicate for `topic`.
///
/// Eligible iff `state ∈ {Active, PiReviewed}` AND
/// [`state::count_open_hard_questions`]`(topic.root) == 0`. Every other
/// case is excluded with a fixed, PI-facing reason:
///
/// - `needs-pi-review` → always excluded ("run `umbod ack`") — no
///   resolution-shaped reactivation; the PI must explicitly ack.
/// - `active` / `pi-reviewed` with at least one open hard question →
///   excluded ("blocked: N open hard question(s)"). This is *derived*
///   from `QUESTIONS.md` content at evaluation time, not a persisted
///   FSM state.
/// - `blocked` (the persisted state some legacy topics still carry
///   from before auto-flip was retired) → excluded with the same
///   derived "blocked: N open hard question(s)" reason, since
///   hard-question count — not the persisted label — is the actual
///   gate.
/// - `paused` / `stalled` / `closed` → excluded with their respective
///   PI-facing reasons.
///
/// A `QUESTIONS.md` that fails to parse is treated as zero open hard
/// questions (mirrors the permissive fallback every other read-only
/// preview path in this codebase already uses for this count) so a
/// malformed file cannot silently wedge selection.
#[must_use]
pub fn topic_eligibility(topic: &Topic) -> Eligibility {
    match topic.status.state {
        TopicState::Active | TopicState::PiReviewed => {
            let hard_open = state::count_open_hard_questions(&topic.root).unwrap_or(0);
            if hard_open == 0 {
                Eligibility::Eligible
            } else {
                Eligibility::Excluded(format!("blocked: {hard_open} open hard question(s)"))
            }
        }
        TopicState::NeedsPiReview => Eligibility::Excluded("run `umbod ack`".to_owned()),
        TopicState::Blocked => {
            let hard_open = state::count_open_hard_questions(&topic.root).unwrap_or(0);
            Eligibility::Excluded(format!("blocked: {hard_open} open hard question(s)"))
        }
        TopicState::Paused => {
            Eligibility::Excluded("state paused (run `umbod resume`)".to_owned())
        }
        TopicState::Stalled => {
            Eligibility::Excluded("state stalled (run `umbod resume`)".to_owned())
        }
        TopicState::Closed => Eligibility::Excluded("state closed".to_owned()),
    }
}

// ---------------------------------------------------------------------------
// Ranked selection
// ---------------------------------------------------------------------------

/// Filter `topics` to [`Eligibility::Eligible`] and return the top-ranked
/// one, or `None` if none are eligible.
///
/// Ranking key is unchanged from the pre-consolidation algorithm —
/// `(priority, first-cycle bump, last-cycle mtime)`, computed by
/// [`crate::topics::rank_key`]. This function is the sole caller of
/// both [`topic_eligibility`] and `rank_key`, so `topics::select_next_topic`
/// and `commands::pi::next` can each delegate here instead of
/// re-implementing the filter + sort pipeline.
#[must_use]
pub fn select_ranked(topics: Vec<Topic>, clock: &dyn CycleClock) -> Option<Topic> {
    let mut eligible: Vec<Topic> = topics
        .into_iter()
        .filter(|t| topic_eligibility(t).is_eligible())
        .collect();
    // Stable sort preserves enumeration order (slug-sorted) as the final
    // tiebreak for fully-equal keys — see `rank_key`'s doc comment.
    eligible.sort_by_key(|t| rank_key(t, clock));
    eligible.into_iter().next()
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Priority, ReviewCadence, StatusFrontmatter};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::tempdir;

    /// Build a minimal on-disk topic and return its [`Topic`] descriptor.
    fn make_topic(root: &std::path::Path, slug: &str, state: TopicState) -> Topic {
        let topic_dir = root.join("__threads__").join(slug);
        fs::create_dir_all(&topic_dir).unwrap();
        let fm = StatusFrontmatter {
            topic: slug.to_owned(),
            state,
            priority: Priority::Normal,
            review_cadence: ReviewCadence::PerCycle,
            stall_threshold: 3,
            escalation_reason: None,
            proposed_resolution: false,
        };
        let yaml = serde_yaml::to_string(&fm).unwrap();
        fs::write(topic_dir.join("STATUS.md"), format!("---\n{yaml}---\nbody\n")).unwrap();
        fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
        fs::write(topic_dir.join("INBOX.md"), "").unwrap();
        fs::write(topic_dir.join("QUESTIONS.md"), "").unwrap();
        Topic {
            slug: slug.to_owned(),
            status: fm,
            intent_path: topic_dir.join("INTENT.md"),
            inbox_path: topic_dir.join("INBOX.md"),
            questions_path: topic_dir.join("QUESTIONS.md"),
            status_path: topic_dir.join("STATUS.md"),
            cycles_dir: topic_dir.join("cycles"),
            root: topic_dir,
        }
    }

    fn write_open_hard_question(topic: &Topic) {
        fs::write(
            &topic.questions_path,
            "# Questions\n\n## Q-001 Open hard question?\n*answer:*\n\n",
        )
        .unwrap();
    }

    fn tmp_root() -> (tempfile::TempDir, PathBuf) {
        let dir = tempdir().unwrap();
        let root = dir.path().to_path_buf();
        (dir, root)
    }

    #[test]
    fn topic_eligibility_active_with_no_open_questions_is_eligible() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::Active);
        assert_eq!(topic_eligibility(&topic), Eligibility::Eligible);
    }

    #[test]
    fn topic_eligibility_pi_reviewed_with_no_open_questions_is_eligible() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::PiReviewed);
        assert_eq!(topic_eligibility(&topic), Eligibility::Eligible);
    }

    #[test]
    fn topic_eligibility_needs_pi_review_is_always_excluded() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::NeedsPiReview);
        let elig = topic_eligibility(&topic);
        assert!(!elig.is_eligible());
        assert_eq!(elig.reason(), Some("run `umbod ack`"));
    }

    #[test]
    fn topic_eligibility_active_with_open_hard_question_is_excluded() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::Active);
        write_open_hard_question(&topic);
        let elig = topic_eligibility(&topic);
        assert!(!elig.is_eligible());
        assert_eq!(
            elig.reason(),
            Some("blocked: 1 open hard question(s)"),
            "reason must be derived from the live hard-question count",
        );
    }

    #[test]
    fn topic_eligibility_pi_reviewed_with_open_hard_question_is_excluded() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::PiReviewed);
        write_open_hard_question(&topic);
        assert!(!topic_eligibility(&topic).is_eligible());
    }

    #[test]
    fn topic_eligibility_persisted_blocked_is_excluded() {
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::Blocked);
        write_open_hard_question(&topic);
        let elig = topic_eligibility(&topic);
        assert!(!elig.is_eligible());
        assert_eq!(elig.reason(), Some("blocked: 1 open hard question(s)"));
    }

    #[test]
    fn topic_eligibility_paused_stalled_closed_are_excluded() {
        let (_dir, root) = tmp_root();
        for (slug, state) in [
            ("p", TopicState::Paused),
            ("s", TopicState::Stalled),
            ("c", TopicState::Closed),
        ] {
            let topic = make_topic(&root, slug, state);
            assert!(!topic_eligibility(&topic).is_eligible(), "{slug} must be excluded");
        }
    }

    #[test]
    fn topic_eligibility_soft_only_is_eligible() {
        // A `*priority: soft*` open question surfaces in `umbod questions`
        // but must not gate the FSM — only *hard* open questions count
        // towards `state::count_open_hard_questions`.
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::Active);
        fs::write(
            &topic.questions_path,
            "# Questions\n\n## Q-001 Soft steering question?\n*priority: soft*\n*answer:*\n\n",
        )
        .unwrap();
        assert_eq!(
            topic_eligibility(&topic),
            Eligibility::Eligible,
            "a soft-only open question must not exclude the topic",
        );
    }

    #[test]
    fn topic_eligibility_legacy_no_priority_is_excluded() {
        // `QUESTIONS.md` authored before the `*priority:*` field existed
        // carries no priority line at all for its open question. Per
        // `QuestionPriority::default` this parses as `Hard` (the legacy
        // behaviour), so it must still gate selection exactly like an
        // explicit `*priority: hard*` line would.
        let (_dir, root) = tmp_root();
        let topic = make_topic(&root, "alpha", TopicState::Active);
        fs::write(
            &topic.questions_path,
            "# Questions\n\n## Q-001 Legacy question with no priority line?\n*answer:*\n\n",
        )
        .unwrap();
        let elig = topic_eligibility(&topic);
        assert!(
            !elig.is_eligible(),
            "a legacy no-priority open question must be treated as hard and exclude",
        );
        assert_eq!(elig.reason(), Some("blocked: 1 open hard question(s)"));
    }
}
