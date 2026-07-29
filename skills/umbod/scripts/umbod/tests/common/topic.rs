//! Shared "default `STATUS.md` frontmatter" fixture.

use umbod::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};

/// A minimal, valid [`StatusFrontmatter`] for `slug` in `state`: normal
/// priority, per-cycle review cadence, stall threshold 3, no escalation
/// or proposed-resolution flags set.
pub fn default_status(slug: &str, state: TopicState) -> StatusFrontmatter {
    StatusFrontmatter {
        topic: slug.to_owned(),
        state,
        priority: Priority::Normal,
        review_cadence: ReviewCadence::PerCycle,
        stall_threshold: 3,
        escalation_reason: None,
        proposed_resolution: false,
    }
}
