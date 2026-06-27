//! Integration tests for the topic FSM (`state::can_transition`).
//!
//! Mirrors the FSM diagram in R01 §"Minimal FSM for asymmetric LLM↔PI work".
//! Every legal edge is exercised in `legal_*` tests; a representative sample
//! of illegal edges is exercised in `illegal_*` tests so a typo in the match
//! arms breaks at least one test.

use umbod::state::{can_transition, TopicState, TransitionError, Trigger};

// ----- Legal transitions: one test per edge ---------------------------------

#[test]
fn state_transitions_legal_active_to_needs_pi_review_via_cycle_completed() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::CycleCompleted),
        Ok(TopicState::NeedsPiReview)
    );
}

#[test]
fn state_transitions_legal_active_to_needs_pi_review_via_escalation() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::EscalationTriggered),
        Ok(TopicState::NeedsPiReview)
    );
}

#[test]
fn state_transitions_legal_active_to_needs_pi_review_via_proposed_resolution() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::ProposedResolution),
        Ok(TopicState::NeedsPiReview)
    );
}

#[test]
fn state_transitions_legal_active_to_blocked_via_llm_ask() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::LlmAsk),
        Ok(TopicState::Blocked)
    );
}

#[test]
fn state_transitions_legal_active_to_paused_via_umbod_pause() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::UmbodPause),
        Ok(TopicState::Paused)
    );
}

#[test]
fn state_transitions_legal_active_to_closed_via_umbod_close() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_active_to_stalled_via_threshold() {
    assert_eq!(
        can_transition(TopicState::Active, Trigger::StallThresholdReached),
        Ok(TopicState::Stalled)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_pi_reviewed_via_pi_ack() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::PiAck),
        Ok(TopicState::PiReviewed)
    );
}

#[test]
fn state_transitions_legal_pi_reviewed_to_active_via_cycle_started() {
    assert_eq!(
        can_transition(TopicState::PiReviewed, Trigger::CycleStarted),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_pi_reviewed_to_paused_via_umbod_pause() {
    assert_eq!(
        can_transition(TopicState::PiReviewed, Trigger::UmbodPause),
        Ok(TopicState::Paused)
    );
}

#[test]
fn state_transitions_legal_pi_reviewed_to_closed_via_umbod_close() {
    assert_eq!(
        can_transition(TopicState::PiReviewed, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_active_via_question_answered() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::QuestionAnswered),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_active_via_intent_revised() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::IntentRevised),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_active_via_inbox_re_cycle() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::InboxReCycle),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_paused() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::UmbodPause),
        Ok(TopicState::Paused)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_closed() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_needs_pi_review_to_stalled() {
    assert_eq!(
        can_transition(TopicState::NeedsPiReview, Trigger::StallThresholdReached),
        Ok(TopicState::Stalled)
    );
}

#[test]
fn state_transitions_legal_blocked_to_active_via_question_answered() {
    assert_eq!(
        can_transition(TopicState::Blocked, Trigger::QuestionAnswered),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_blocked_to_paused() {
    assert_eq!(
        can_transition(TopicState::Blocked, Trigger::UmbodPause),
        Ok(TopicState::Paused)
    );
}

#[test]
fn state_transitions_legal_blocked_to_closed() {
    assert_eq!(
        can_transition(TopicState::Blocked, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_paused_to_active_via_resume() {
    assert_eq!(
        can_transition(TopicState::Paused, Trigger::UmbodResume),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_paused_to_closed() {
    assert_eq!(
        can_transition(TopicState::Paused, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_stalled_to_active_via_resume() {
    assert_eq!(
        can_transition(TopicState::Stalled, Trigger::UmbodResume),
        Ok(TopicState::Active)
    );
}

#[test]
fn state_transitions_legal_stalled_to_closed() {
    assert_eq!(
        can_transition(TopicState::Stalled, Trigger::UmbodClose),
        Ok(TopicState::Closed)
    );
}

#[test]
fn state_transitions_legal_closed_to_active_via_reopen() {
    assert_eq!(
        can_transition(TopicState::Closed, Trigger::UmbodReopen),
        Ok(TopicState::Active)
    );
}

// ----- Illegal transitions: representative sample ---------------------------

#[test]
fn state_transitions_illegal_active_to_active_via_pi_ack() {
    // PiAck only matters in NeedsPiReview; firing it on Active is a
    // caller bug (auto-flip should not synthesize the trigger).
    let err = can_transition(TopicState::Active, Trigger::PiAck).unwrap_err();
    assert_eq!(
        err,
        TransitionError::Illegal {
            from: TopicState::Active,
            trigger: Trigger::PiAck,
        }
    );
}

#[test]
fn state_transitions_illegal_stalled_does_not_auto_flip_on_signal() {
    // Per design plan: stalled does NOT auto-flip on resolution-shaped
    // signal — only `umbod resume` exits.
    for trigger in [
        Trigger::PiAck,
        Trigger::QuestionAnswered,
        Trigger::IntentRevised,
        Trigger::InboxReCycle,
    ] {
        assert!(
            can_transition(TopicState::Stalled, trigger).is_err(),
            "Stalled must not auto-flip on {trigger:?}"
        );
    }
}

#[test]
fn state_transitions_illegal_closed_terminal_for_most_triggers() {
    // From Closed only UmbodReopen is legal.
    for trigger in [
        Trigger::CycleCompleted,
        Trigger::PiAck,
        Trigger::UmbodPause,
        Trigger::UmbodResume,
        Trigger::UmbodClose,
        Trigger::LlmAsk,
        Trigger::StallThresholdReached,
    ] {
        assert!(
            can_transition(TopicState::Closed, trigger).is_err(),
            "Closed must reject {trigger:?}"
        );
    }
}

#[test]
fn state_transitions_illegal_paused_ignores_resolution_signals() {
    // Paused is PI intent — it cannot be lifted by content signals,
    // only by `umbod resume` or `umbod close`.
    for trigger in [
        Trigger::PiAck,
        Trigger::QuestionAnswered,
        Trigger::IntentRevised,
        Trigger::InboxReCycle,
        Trigger::CycleCompleted,
    ] {
        assert!(
            can_transition(TopicState::Paused, trigger).is_err(),
            "Paused must reject {trigger:?}"
        );
    }
}

#[test]
fn state_transitions_illegal_blocked_to_active_via_pi_ack() {
    // Blocked only exits via QuestionAnswered (after all questions filled),
    // not via the generic `umbod ack` signal.
    assert!(can_transition(TopicState::Blocked, Trigger::PiAck).is_err());
}

#[test]
fn state_transitions_illegal_pi_reviewed_rejects_non_consume_triggers() {
    // PiReviewed only exits via CycleStarted (begin-cycle consumption),
    // UmbodPause, or UmbodClose. Everything else is a caller bug.
    for trigger in [
        Trigger::PiAck,
        Trigger::QuestionAnswered,
        Trigger::IntentRevised,
        Trigger::InboxReCycle,
        Trigger::CycleCompleted,
        Trigger::LlmAsk,
        Trigger::UmbodResume,
        Trigger::UmbodReopen,
        Trigger::EscalationTriggered,
        Trigger::ProposedResolution,
        Trigger::StallThresholdReached,
    ] {
        assert!(
            can_transition(TopicState::PiReviewed, trigger).is_err(),
            "PiReviewed must reject {trigger:?}"
        );
    }
}

#[test]
fn state_transitions_illegal_cycle_started_only_from_pi_reviewed() {
    // CycleStarted is the begin-cycle consumption edge; it is legal only
    // from PiReviewed.
    for from in [
        TopicState::Active,
        TopicState::NeedsPiReview,
        TopicState::Blocked,
        TopicState::Paused,
        TopicState::Stalled,
        TopicState::Closed,
    ] {
        assert!(
            can_transition(from, Trigger::CycleStarted).is_err(),
            "CycleStarted must be illegal from {from}"
        );
    }
}

#[test]
fn state_transitions_display_renders_kebab_case() {
    assert_eq!(TopicState::Active.to_string(), "active");
    assert_eq!(TopicState::NeedsPiReview.to_string(), "needs-pi-review");
    assert_eq!(TopicState::PiReviewed.to_string(), "pi-reviewed");
    assert_eq!(TopicState::Blocked.to_string(), "blocked");
    assert_eq!(TopicState::Paused.to_string(), "paused");
    assert_eq!(TopicState::Stalled.to_string(), "stalled");
    assert_eq!(TopicState::Closed.to_string(), "closed");
}
