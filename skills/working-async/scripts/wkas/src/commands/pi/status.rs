//! `wkas status` — the morning-coffee per-topic dashboard.
//!
//! Renders one row per topic with: state, priority, last-cycle outcome,
//! open-question count, escalation flag, age since the most recent PI
//! signal, the auto-flips that *would* fire on the next wake (preview),
//! and the stall-counter status (`⚠` at threshold-1, `✗` at threshold
//! while `Stalled`).
//!
//! Pure read-side. The handler does not mutate STATUS; auto-flip
//! preview is computed via [`crate::state::classify_signal`] against
//! the latest cycle's snapshot ref so the PI sees the same answer
//! `wkas wake` would surface, without touching the FSM.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context as _, Result};
use git2::Repository;
use serde_json::json;

use crate::commands::pi::style::{Styler, Tier};
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::git_ops::GitSnapshotLoader;
use crate::questions::count_open;
use crate::state::{
    classify_signal, count_open_hard_questions, read_stall_counter, AutoFlipEvent, Priority,
    SignalClass, StatusFrontmatter, TopicState,
};
use crate::topics::{enumerate_topics, Topic};

/// One topic's row in the dashboard, post-aggregation.
#[derive(Debug, Clone)]
struct StatusRow {
    /// Topic slug.
    slug: String,
    /// Current FSM state.
    state: TopicState,
    /// PI-set priority.
    priority: Priority,
    /// Last-cycle outcome (lowercase-kebab string), or `None` when no
    /// cycles yet.
    last_outcome: Option<String>,
    /// Number of open questions.
    open_questions: usize,
    /// `true` when STATUS frontmatter has a non-empty `escalation_reason`.
    escalated: bool,
    /// Stall-counter value.
    stall_counter: u32,
    /// Stall threshold copied from STATUS.
    stall_threshold: u32,
    /// Days since the last PI-touch on any of the four PI files
    /// (`None` when none of the files exist).
    age_days: Option<u64>,
    /// String tag for any auto-flips that would fire on the next wake;
    /// empty when none.
    next_flips: Vec<String>,
}

/// Run `wkas status` on `project_root`, writing to stdout.
///
/// `detailed` toggles the optional STATUS-frontmatter dump under each
/// row. `json` switches the output to a stable JSON shape.
/// `no_color` forwards the global `--no-color` flag to the renderer.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` cannot be enumerated;
/// - any topic's STATUS / QUESTIONS file fails to parse;
/// - the underlying git repository cannot be discovered (auto-flip
///   preview opens it via [`Repository::discover`]).
pub fn run_status(
    project_root: &Path,
    detailed: bool,
    json_mode: bool,
    no_color: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_status_to(project_root, detailed, json_mode, no_color, &mut stdout)
}

/// Same as [`run_status`] but renders into the supplied writer.
///
/// Tests use this entry point to capture output into a `Vec<u8>`
/// without redirecting process-level stdout.
///
/// # Errors
///
/// See [`run_status`]. Additionally returns I/O errors from `out`.
pub fn run_status_to<W: std::io::Write>(
    project_root: &Path,
    detailed: bool,
    json_mode: bool,
    no_color: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;

    // Best-effort repository handle for auto-flip preview. A missing
    // git repo is not fatal for `status` — the preview column simply
    // collapses to `()`.
    let repo = Repository::discover(project_root).ok();

    let now = SystemTime::now();
    let mut rows: Vec<StatusRow> = Vec::with_capacity(topics.len());
    for topic in &topics {
        rows.push(build_row(topic, repo.as_ref(), now)?);
    }

    if json_mode {
        writeln!(out, "{}", render_status_json(&rows, detailed, &topics))?;
    } else {
        let styler = Styler::new(no_color);
        let rendered = render_status_human(&rows, detailed, &topics, &styler);
        write!(out, "{rendered}")?;
    }
    Ok(())
}

/// Build one [`StatusRow`] for `topic`.
fn build_row(topic: &Topic, repo: Option<&Repository>, now: SystemTime) -> Result<StatusRow> {
    let last_cycle = latest_cycle(topic).ok().flatten();
    let last_outcome = last_cycle
        .and_then(|n| {
            let handoff_path = cycle_dir_path(topic, n).join("HANDOFF.md");
            validate_handoff(&handoff_path).ok()
        })
        .map(|fm: HandoffFrontmatter| outcome_label(&fm).to_owned());

    let open_questions = count_open(topic).unwrap_or(0);

    let escalated = topic
        .status
        .escalation_reason
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());

    let stall_counter = read_stall_counter(&topic.root).unwrap_or(0);
    let stall_threshold = topic.status.stall_threshold;
    let age_days = compute_age_days(topic, now);
    let next_flips = preview_next_flips(topic, repo);

    Ok(StatusRow {
        slug: topic.slug.clone(),
        state: topic.status.state,
        priority: topic.status.priority,
        last_outcome,
        open_questions,
        escalated,
        stall_counter,
        stall_threshold,
        age_days,
        next_flips,
    })
}

/// Compute the age in whole days since the most recent PI-file mtime.
/// Returns `None` when none of the four PI files yields a mtime.
fn compute_age_days(topic: &Topic, now: SystemTime) -> Option<u64> {
    let mut latest: Option<SystemTime> = None;
    for path in [
        &topic.intent_path,
        &topic.inbox_path,
        &topic.questions_path,
        &topic.status_path,
    ] {
        if let Ok(meta) = fs::metadata(path) {
            if let Ok(t) = meta.modified() {
                latest = Some(latest.map_or(t, |prev| prev.max(t)));
            }
        }
    }
    let latest = latest?;
    let elapsed = now.duration_since(latest).ok()?;
    // CAST: `as_secs()` returns u64; dividing by 86_400 stays in u64.
    // No truncation since both operands are u64.
    Some(elapsed.as_secs() / 86_400)
}

/// Preview which auto-flips would fire on the next wake without
/// mutating any state. Returns short string tags for the renderer.
fn preview_next_flips(topic: &Topic, repo: Option<&Repository>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let status = &topic.status;
    match status.state {
        TopicState::NeedsPiReview => {
            if let Some(repo) = repo {
                let loader = GitSnapshotLoader::new(repo);
                if let Ok(signal) = classify_signal(&topic.root, &topic.slug, &loader) {
                    if signal.is_resolution_shaped() {
                        let evt = AutoFlipEvent::NeedsPiReviewToActive { signal };
                        out.push(flip_label(&evt));
                    }
                }
            }
        }
        TopicState::Blocked => {
            // Parity with the real wake auto-flip: only *hard* open questions
            // gate the unblock.
            if count_open_hard_questions(&topic.root).unwrap_or(0) == 0 {
                out.push(flip_label(&AutoFlipEvent::BlockedToActive));
            }
        }
        TopicState::Active => {
            let counter = read_stall_counter(&topic.root).unwrap_or(0);
            if counter >= status.stall_threshold {
                out.push(flip_label(&AutoFlipEvent::FlippedToStalled { counter }));
            }
        }
        // PiReviewed is consumed at begin-cycle, not at wake — no flip to
        // preview here.
        TopicState::PiReviewed => {}
        // EXPLICIT: Stalled / Paused / Closed have no auto-flips by
        // design (R01 "B2 brake against deferred-decision spirals" and
        // PI-intent states must not be lifted by filesystem signals).
        TopicState::Stalled | TopicState::Paused | TopicState::Closed => {}
    }
    out
}

/// Short human-readable label for an auto-flip event.
fn flip_label(evt: &AutoFlipEvent) -> String {
    match evt {
        AutoFlipEvent::NeedsPiReviewToActive { signal } => {
            format!("needs-pi-review→active ({})", signal_label(signal))
        }
        AutoFlipEvent::BlockedToActive => {
            "blocked→active (all hard questions answered)".to_owned()
        }
        AutoFlipEvent::ActiveToBlocked { hard_open } => {
            format!("active→blocked (hard open: {hard_open})")
        }
        AutoFlipEvent::FlippedToStalled { counter } => {
            format!("active→stalled (counter={counter})")
        }
    }
}

/// Short label for a [`SignalClass`].
fn signal_label(s: &SignalClass) -> &'static str {
    match s {
        SignalClass::QuestionAnswered { .. } => "question-answered",
        SignalClass::IntentRevised => "intent-revised",
        SignalClass::InboxReCycle { .. } => "inbox-re-cycle",
        SignalClass::Ambient => "ambient",
        SignalClass::None => "none",
    }
}

/// String label for a HANDOFF outcome (matches the kebab-case YAML form).
fn outcome_label(fm: &HandoffFrontmatter) -> &'static str {
    match fm.outcome {
        crate::cli::CycleOutcome::Open => "open",
        crate::cli::CycleOutcome::ProposedResolution => "proposed-resolution",
        crate::cli::CycleOutcome::BlockedOnQuestions => "blocked-on-questions",
        crate::cli::CycleOutcome::Escalated => "escalated",
    }
}

/// Pretty-print a priority enum.
fn priority_str(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}

/// Map a state to its semantic styling tier for the `state` column.
fn state_tier(state: TopicState) -> Tier {
    match state {
        TopicState::Active | TopicState::PiReviewed => Tier::Active,
        TopicState::NeedsPiReview => Tier::Warn,
        TopicState::Blocked | TopicState::Stalled => Tier::Bad,
        TopicState::Paused | TopicState::Closed => Tier::Muted,
    }
}

/// Render the dashboard as plain ASCII (with optional ANSI styling).
fn render_status_human(
    rows: &[StatusRow],
    detailed: bool,
    topics: &[Topic],
    styler: &Styler,
) -> String {
    let header = format!(
        "{:<24} {:<16} {:<8} {:<22} {:>8} {:<10} {:<12} {:<14} {}\n",
        "topic",
        "state",
        "priority",
        "last-outcome",
        "open-Qs",
        "escalated",
        "age(days)",
        "stall",
        "next-flips",
    );
    let mut out = String::new();
    out.push_str(&header);

    if rows.is_empty() {
        out.push_str("(no topics under __threads__/)\n");
        return out;
    }

    for (idx, row) in rows.iter().enumerate() {
        let state_text = format!("{}", row.state);
        let state_painted = styler.paint(state_tier(row.state), &state_text);
        let stall_repr = stall_repr(row);
        let stall_painted = match stall_tier(row) {
            Tier::Plain => stall_repr.clone(),
            t => styler.paint(t, &stall_repr),
        };
        let escalated_repr = if row.escalated { "yes" } else { "no" };
        let escalated_painted = if row.escalated {
            styler.paint(Tier::Bad, escalated_repr)
        } else {
            escalated_repr.to_owned()
        };
        let age_repr = match row.age_days {
            Some(d) => d.to_string(),
            None => "-".to_owned(),
        };
        let last_outcome = row.last_outcome.as_deref().unwrap_or("-");
        let flips = if row.next_flips.is_empty() {
            "-".to_owned()
        } else {
            row.next_flips.join(", ")
        };

        // Width-aware printing: ANSI escapes occupy bytes but no
        // display columns, so we pad on the *unstyled* repr first
        // (subtract padded length from styled length when injecting).
        let row_line = format!(
            "{slug:<24} {state:<16} {prio:<8} {outcome:<22} {open:>8} {esc:<10} {age:<12} {stall:<14} {flips}\n",
            slug = row.slug,
            state = display_padded(&state_text, &state_painted, 16),
            prio = priority_str(row.priority),
            outcome = last_outcome,
            open = row.open_questions,
            esc = display_padded(escalated_repr, &escalated_painted, 10),
            age = age_repr,
            stall = display_padded(&stall_repr, &stall_painted, 14),
            flips = flips,
        );
        out.push_str(&row_line);

        if detailed {
            // INDEX: indices into `topics` align with `rows` because
            // `build_row` was called once per topic in order.
            let frontmatter = topic_frontmatter_dump(&topics[idx].status);
            out.push_str(&frontmatter);
        }
    }
    out
}

/// Build a string that pads `painted` so the *visible* width matches
/// `width`, accounting for the unstyled `raw` baseline.
fn display_padded(raw: &str, painted: &str, width: usize) -> String {
    let raw_w = raw.chars().count();
    if raw_w >= width {
        return painted.to_owned();
    }
    let pad = width - raw_w;
    format!("{painted}{:pad$}", "", pad = pad)
}

/// Stall-counter text repr ("0/3", "2/3 ⚠", "3/3 ✗").
fn stall_repr(row: &StatusRow) -> String {
    let base = format!("{}/{}", row.stall_counter, row.stall_threshold);
    if row.state == TopicState::Stalled && row.stall_counter >= row.stall_threshold {
        format!("{base} (stalled)")
    } else if row.stall_threshold > 0 && row.stall_counter + 1 == row.stall_threshold {
        format!("{base} (warn)")
    } else {
        base
    }
}

/// Tier for the stall column. Stalled topic at threshold = red;
/// counter at threshold-1 = yellow warn; otherwise plain.
fn stall_tier(row: &StatusRow) -> Tier {
    if row.state == TopicState::Stalled && row.stall_counter >= row.stall_threshold {
        Tier::Bad
    } else if row.stall_threshold > 0 && row.stall_counter + 1 == row.stall_threshold {
        Tier::Warn
    } else {
        Tier::Plain
    }
}

/// Multi-line dump of a topic's STATUS frontmatter (used by `--detailed`).
fn topic_frontmatter_dump(fm: &StatusFrontmatter) -> String {
    let mut out = String::new();
    out.push_str(&format!("    topic: {}\n", fm.topic));
    out.push_str(&format!("    state: {}\n", fm.state));
    out.push_str(&format!("    priority: {}\n", priority_str(fm.priority)));
    let cadence = match fm.review_cadence {
        crate::state::ReviewCadence::PerCycle => "per-cycle",
        crate::state::ReviewCadence::OnMilestones => "on-milestones",
    };
    out.push_str(&format!("    review_cadence: {cadence}\n"));
    out.push_str(&format!("    stall_threshold: {}\n", fm.stall_threshold));
    out.push_str(&format!(
        "    escalation_reason: {}\n",
        fm.escalation_reason.as_deref().unwrap_or("-"),
    ));
    out.push_str(&format!(
        "    proposed_resolution: {}\n",
        fm.proposed_resolution,
    ));
    out
}

/// Render the dashboard as JSON.
fn render_status_json(rows: &[StatusRow], detailed: bool, topics: &[Topic]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .enumerate()
        .map(|(idx, row)| {
            // The `slug` alias mirrors the cmd_ux_polish leaf spec
            // ("each has `slug`, `state`, `priority`"); the original
            // `topic` field stays populated so earlier dashboard tests
            // keep passing.
            let mut obj = json!({
                "topic": row.slug,
                "slug": row.slug,
                "state": format!("{}", row.state),
                "priority": priority_str(row.priority),
                "last_outcome": row.last_outcome,
                "open_questions": row.open_questions,
                "escalated": row.escalated,
                "age_days": row.age_days,
                "stall_counter": row.stall_counter,
                "stall_threshold": row.stall_threshold,
                "next_flips": row.next_flips,
            });
            if detailed {
                // INDEX: rows and topics align by construction.
                let fm = &topics[idx].status;
                obj.as_object_mut().expect("json object").insert(
                    "frontmatter".to_owned(),
                    json!({
                        "topic": fm.topic,
                        "state": format!("{}", fm.state),
                        "priority": priority_str(fm.priority),
                        "review_cadence": match fm.review_cadence {
                            crate::state::ReviewCadence::PerCycle => "per-cycle",
                            crate::state::ReviewCadence::OnMilestones => "on-milestones",
                        },
                        "stall_threshold": fm.stall_threshold,
                        "escalation_reason": fm.escalation_reason,
                        "proposed_resolution": fm.proposed_resolution,
                    }),
                );
            }
            obj
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_owned())
}
