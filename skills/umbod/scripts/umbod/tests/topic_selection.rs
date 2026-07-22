//! Integration tests for `topics::select_next_topic` ranking.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use tempfile::tempdir;
use umbod::state::{Priority, ReviewCadence, StatusFrontmatter, TopicState};
use umbod::topics::{enumerate_topics, select_next_topic, CycleClock, Topic};

// --- fixtures --------------------------------------------------------------

fn write_status(
    project_root: &Path,
    slug: &str,
    state: TopicState,
    priority: Priority,
) {
    let topic_dir = project_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let prio = match priority {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    };
    let st = match state {
        TopicState::Active => "active",
        TopicState::NeedsPiReview => "needs-pi-review",
        TopicState::PiReviewed => "pi-reviewed",
        TopicState::Blocked => "blocked",
        TopicState::Paused => "paused",
        TopicState::Stalled => "stalled",
        TopicState::Closed => "closed",
    };
    let raw = format!("---\ntopic: {slug}\nstate: {st}\npriority: {prio}\n---\nbody\n");
    fs::write(topic_dir.join("STATUS.md"), raw).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "").unwrap();
}

fn make_cycles_dir(project_root: &Path, slug: &str) {
    fs::create_dir_all(
        project_root
            .join("__threads__")
            .join(slug)
            .join("cycles")
            .join("cycle-001"),
    )
    .unwrap();
}

#[derive(Default)]
struct StubClock {
    by_slug: HashMap<String, SystemTime>,
}

impl StubClock {
    fn set(&mut self, slug: &str, t: SystemTime) {
        self.by_slug.insert(slug.to_owned(), t);
    }
}

impl CycleClock for StubClock {
    fn last_cycle_mtime(&self, topic: &Topic) -> Option<SystemTime> {
        self.by_slug.get(&topic.slug).copied()
    }
}

// --- selection tests -------------------------------------------------------

#[test]
fn topic_selection_returns_none_when_no_topics() {
    let topics: Vec<Topic> = Vec::new();
    let clock = StubClock::default();
    assert!(select_next_topic(topics, &clock).is_none());
}

#[test]
fn topic_selection_returns_none_when_no_active_topics() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Paused, Priority::High);
    write_status(dir.path(), "beta", TopicState::Closed, Priority::Normal);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    assert!(select_next_topic(topics, &clock).is_none());
}

#[test]
fn topic_selection_filters_to_active_only() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    write_status(dir.path(), "beta", TopicState::NeedsPiReview, Priority::High);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    // Despite beta having higher priority, only alpha is Active.
    assert_eq!(pick.slug, "alpha");
}

#[test]
fn topic_selection_pi_reviewed_is_wake_eligible() {
    // A `pi-reviewed` topic (PI acked) is wake-eligible just like `active`.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::PiReviewed, Priority::Normal);
    write_status(dir.path(), "beta", TopicState::NeedsPiReview, Priority::High);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).expect("pi-reviewed must be selectable");
    assert_eq!(pick.slug, "alpha");
}

#[test]
fn topic_selection_pi_reviewed_ranks_with_active_by_priority() {
    // `pi-reviewed` and `active` rank on the same keys; higher priority wins.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    write_status(dir.path(), "beta", TopicState::PiReviewed, Priority::High);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "beta", "high-priority pi-reviewed must beat normal active");
}

#[test]
fn topic_selection_high_priority_wins() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    write_status(dir.path(), "beta", TopicState::Active, Priority::High);
    write_status(dir.path(), "gamma", TopicState::Active, Priority::Low);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "beta");
}

#[test]
fn topic_selection_priority_ordering_high_normal_low() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Low);
    write_status(dir.path(), "beta", TopicState::Active, Priority::Normal);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "beta", "Normal must beat Low");
}

#[test]
fn topic_selection_first_cycle_bump_within_priority_tier() {
    // Both topics are Active + Normal priority. `alpha` has a cycles/
    // dir (so not first cycle); `beta` has none. `beta` should win the
    // first-cycle bump despite both being equal on priority.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    make_cycles_dir(dir.path(), "alpha");
    write_status(dir.path(), "beta", TopicState::Active, Priority::Normal);
    let topics = enumerate_topics(dir.path()).unwrap();
    let mut clock = StubClock::default();
    // Give alpha a very old mtime so it would otherwise win the
    // oldest-mtime tiebreak — confirms first-cycle bump dominates.
    clock.set("alpha", SystemTime::UNIX_EPOCH);
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "beta");
}

#[test]
fn topic_selection_oldest_cycle_wins_among_established() {
    // Both topics are Active + Normal + have cycle dirs. Older mtime
    // wins the tiebreak.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    make_cycles_dir(dir.path(), "alpha");
    write_status(dir.path(), "beta", TopicState::Active, Priority::Normal);
    make_cycles_dir(dir.path(), "beta");

    let topics = enumerate_topics(dir.path()).unwrap();
    let mut clock = StubClock::default();
    let now = SystemTime::now();
    clock.set("alpha", now - Duration::from_secs(3600));
    clock.set("beta", now);

    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "alpha", "older cycle mtime must win");
}

#[test]
fn topic_selection_priority_dominates_first_cycle_bump() {
    // alpha is High but has cycles/ ; beta is Normal first-cycle.
    // Priority is the outermost key, so alpha must win.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::High);
    make_cycles_dir(dir.path(), "alpha");
    write_status(dir.path(), "beta", TopicState::Active, Priority::Normal);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "alpha");
}

#[test]
fn topic_selection_three_tier_full_ranking() {
    // High-no-cycles > High-with-cycles-old > High-with-cycles-new > Normal
    let dir = tempdir().unwrap();
    write_status(dir.path(), "high-fresh", TopicState::Active, Priority::High);
    write_status(dir.path(), "high-old", TopicState::Active, Priority::High);
    make_cycles_dir(dir.path(), "high-old");
    write_status(dir.path(), "high-new", TopicState::Active, Priority::High);
    make_cycles_dir(dir.path(), "high-new");
    write_status(dir.path(), "norm", TopicState::Active, Priority::Normal);

    let topics = enumerate_topics(dir.path()).unwrap();
    let mut clock = StubClock::default();
    let now = SystemTime::now();
    clock.set("high-old", now - Duration::from_secs(3600));
    clock.set("high-new", now);

    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(
        pick.slug, "high-fresh",
        "first-cycle high-priority topic wins overall"
    );
}

// --- is_first_cycle (Topic helper) -----------------------------------------

#[test]
fn topic_selection_topic_is_first_cycle_true_when_no_cycles_dir() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    let topic = enumerate_topics(dir.path()).unwrap().pop().unwrap();
    assert!(topic.is_first_cycle());
}

#[test]
fn topic_selection_topic_is_first_cycle_false_when_cycle_dir_present() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    make_cycles_dir(dir.path(), "alpha");
    let topic = enumerate_topics(dir.path()).unwrap().pop().unwrap();
    assert!(!topic.is_first_cycle());
}

#[test]
fn topic_selection_topic_is_first_cycle_true_when_cycles_empty() {
    // `cycles/` exists but has no `cycle-NNN/` children.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    fs::create_dir_all(
        dir.path()
            .join("__threads__")
            .join("alpha")
            .join("cycles"),
    )
    .unwrap();
    let topic = enumerate_topics(dir.path()).unwrap().pop().unwrap();
    assert!(topic.is_first_cycle());
}

// --- ensure ranking is stable / deterministic ------------------------------

#[test]
fn topic_selection_deterministic_under_full_tie() {
    // Two Active + Normal + first-cycle topics with no clock data.
    // Enumeration sorts slugs lexicographically; selection's stable
    // sort must preserve that order, so the lex-first slug wins.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::Active, Priority::Normal);
    write_status(dir.path(), "beta", TopicState::Active, Priority::Normal);
    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock).unwrap();
    assert_eq!(pick.slug, "alpha");
}

// --- shared_selection_predicate success gates ------------------------------

/// Write an open *hard* question (no `*priority:*` line → defaults to
/// hard) to `slug`'s `QUESTIONS.md`.
fn write_open_hard_question(project_root: &Path, slug: &str) {
    let path = project_root
        .join("__threads__")
        .join(slug)
        .join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 Open hard question?\n*answer:*\n\n",
    )
    .unwrap();
}

#[test]
fn topic_selection_needs_pi_review_is_never_selected_even_with_resolution_shaped_edit() {
    // The old auto-flip preview reactivated `needs-pi-review` topics on a
    // "resolution-shaped" PI edit (answered question / revised intent /
    // tagged inbox re-cycle). The shared predicate removes that entirely:
    // `needs-pi-review` stays excluded until an explicit `umbod ack`,
    // regardless of what INTENT/INBOX/QUESTIONS look like on disk.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::NeedsPiReview, Priority::High);
    // Simulate a PI edit that would have been "resolution-shaped" under
    // the old classify_signal auto-flip: an answered question.
    fs::write(
        dir.path().join("__threads__").join("alpha").join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 Already answered?\n*answer:* yes\n\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("__threads__").join("alpha").join("INTENT.md"),
        "revised intent\n",
    )
    .unwrap();

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    assert!(
        select_next_topic(topics, &clock).is_none(),
        "needs-pi-review must never be selected without an explicit `umbod ack`",
    );
}

#[test]
fn topic_selection_active_with_open_hard_question_is_excluded() {
    // `state ∈ {Active, PiReviewed}` alone is no longer sufficient:
    // eligibility also requires zero open *hard* questions, derived live
    // from QUESTIONS.md rather than from a persisted `blocked` state.
    let dir = tempdir().unwrap();
    write_status(dir.path(), "blocked-ish", TopicState::Active, Priority::High);
    write_open_hard_question(dir.path(), "blocked-ish");
    write_status(dir.path(), "clear", TopicState::Active, Priority::Normal);

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    let pick = select_next_topic(topics, &clock)
        .expect("the topic with no open hard questions must still be selectable");
    assert_eq!(
        pick.slug, "clear",
        "the high-priority topic with an open hard question must be excluded",
    );
}

#[test]
fn topic_selection_pi_reviewed_with_open_hard_question_is_excluded() {
    let dir = tempdir().unwrap();
    write_status(dir.path(), "alpha", TopicState::PiReviewed, Priority::Normal);
    write_open_hard_question(dir.path(), "alpha");

    let topics = enumerate_topics(dir.path()).unwrap();
    let clock = StubClock::default();
    assert!(
        select_next_topic(topics, &clock).is_none(),
        "pi-reviewed with an open hard question must be excluded",
    );
}

// --- StatusFrontmatter / ReviewCadence are still wired through Topic ------

#[test]
fn topic_selection_topic_carries_review_cadence_through_enumeration() {
    let dir = tempdir().unwrap();
    let topic_dir = dir.path().join("__threads__").join("alpha");
    fs::create_dir_all(&topic_dir).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        "---\ntopic: alpha\nstate: active\nreview_cadence: on-milestones\n---\nbody\n",
    )
    .unwrap();
    let topics = enumerate_topics(dir.path()).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].status.review_cadence, ReviewCadence::OnMilestones);
    // Confirm the StatusFrontmatter type is reachable in user code.
    let _: &StatusFrontmatter = &topics[0].status;
}
