//! `wkas asks` — cross-topic question + next-decision dashboard.
//!
//! Aggregates open questions from every topic plus the latest cycle's
//! `next_decision` text. Stalled topics surface the explicit "STALLED
//! — run `wkas resume <topic>`" reminder with pointers to the open
//! questions and the most recent HANDOFF.

use std::path::Path;

use anyhow::{Context as _, Result};
use serde_json::json;

use crate::commands::pi::style::{Styler, Tier};
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::questions::{parse_questions, Question, QuestionPriority};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};

/// Per-topic aggregate surfaced by `wkas asks`.
#[derive(Debug, Clone)]
struct AsksRow {
    /// Topic slug.
    slug: String,
    /// Current FSM state.
    state: TopicState,
    /// Latest HANDOFF.next_decision text, or `None` when the topic
    /// has not finished a cycle.
    next_decision: Option<String>,
    /// Latest cycle number for the HANDOFF / WORKLOG pointer.
    latest_cycle: Option<u32>,
    /// Open questions for the topic, in parser order.
    open_questions: Vec<Question>,
    /// Stalled-topic reminder text (only populated when
    /// `state == Stalled`).
    stall_message: Option<String>,
}

/// Run `wkas asks` against `project_root`, writing to stdout.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or any
/// QUESTIONS.md fails strict parsing.
pub fn run_asks(project_root: &Path, json_mode: bool, no_color: bool) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_asks_to(project_root, json_mode, no_color, &mut stdout)
}

/// Same as [`run_asks`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_asks`]. Additionally returns I/O errors from `out`.
pub fn run_asks_to<W: std::io::Write>(
    project_root: &Path,
    json_mode: bool,
    no_color: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let mut rows: Vec<AsksRow> = Vec::with_capacity(topics.len());
    for topic in &topics {
        rows.push(build_row(topic)?);
    }

    if json_mode {
        writeln!(out, "{}", render_asks_json(&rows))?;
    } else {
        let styler = Styler::new(no_color);
        let rendered = render_asks_human(&rows, &styler);
        write!(out, "{rendered}")?;
    }
    Ok(())
}

/// Build one [`AsksRow`] for `topic`.
fn build_row(topic: &Topic) -> Result<AsksRow> {
    let questions = parse_questions(&topic.questions_path).with_context(|| {
        format!(
            "failed to parse QUESTIONS.md for topic `{}`",
            topic.slug,
        )
    })?;
    let open_questions: Vec<Question> = questions.into_iter().filter(Question::is_open).collect();

    let last_cycle_n = latest_cycle(topic).ok().flatten();
    let next_decision = last_cycle_n
        .and_then(|n| {
            let handoff = cycle_dir_path(topic, n).join("HANDOFF.md");
            validate_handoff(&handoff).ok()
        })
        .map(|fm: HandoffFrontmatter| fm.next_decision);

    let stall_message = if topic.status.state == TopicState::Stalled {
        let cycle_label = last_cycle_n.map_or("(no cycles)".to_owned(), |n| format!("cycle-{n:03}"));
        Some(format!(
            "STALLED — run `wkas resume {slug}` to acknowledge and reactivate. \
             Review open questions in QUESTIONS.md and the latest HANDOFF at {cycle_label}.",
            slug = topic.slug,
        ))
    } else {
        None
    };

    Ok(AsksRow {
        slug: topic.slug.clone(),
        state: topic.status.state,
        next_decision,
        latest_cycle: last_cycle_n,
        open_questions,
        stall_message,
    })
}

fn render_asks_human(rows: &[AsksRow], styler: &Styler) -> String {
    let mut out = String::new();
    if rows.is_empty() {
        out.push_str("(no topics under __threads__/)\n");
        return out;
    }
    for row in rows {
        let header = format!("# {slug} [{state}]\n", slug = row.slug, state = row.state);
        let tier = match row.state {
            TopicState::Active => Tier::Active,
            TopicState::NeedsPiReview => Tier::Warn,
            TopicState::Blocked | TopicState::Stalled => Tier::Bad,
            TopicState::Paused | TopicState::Closed => Tier::Muted,
        };
        out.push_str(&styler.paint(tier, &header));
        if let Some(msg) = &row.stall_message {
            out.push_str(&styler.paint(Tier::Bad, &format!("  {msg}\n")));
        }
        match &row.next_decision {
            Some(nd) => out.push_str(&format!("  next: {nd}\n")),
            None => out.push_str("  next: (no cycle yet)\n"),
        }
        if row.open_questions.is_empty() {
            out.push_str("  open questions: (none)\n");
        } else {
            out.push_str(&format!(
                "  open questions ({n}):\n",
                n = row.open_questions.len(),
            ));
            for q in &row.open_questions {
                // Soft questions get a `[soft]` marker so the PI can
                // tell at a glance which questions actually gate the
                // cycle (hard, unmarked) and which are steering-only.
                let tag = match q.priority {
                    QuestionPriority::Hard => "",
                    QuestionPriority::Soft => " [soft]",
                };
                out.push_str(&format!("    - {} {}{tag}\n", q.id, q.prompt));
            }
        }
        if let Some(n) = row.latest_cycle {
            out.push_str(&format!("  latest cycle: cycle-{n:03}\n"));
        }
        out.push('\n');
    }
    out
}

fn render_asks_json(rows: &[AsksRow]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let qs: Vec<serde_json::Value> = row
                .open_questions
                .iter()
                .map(|q| {
                    let priority_label = match q.priority {
                        QuestionPriority::Hard => "hard",
                        QuestionPriority::Soft => "soft",
                    };
                    json!({
                        "id": q.id,
                        "prompt": q.prompt,
                        "asked_cycle": q.asked_cycle,
                        "priority": priority_label,
                    })
                })
                .collect();
            json!({
                "topic": row.slug,
                "state": format!("{}", row.state),
                "next_decision": row.next_decision,
                "latest_cycle": row.latest_cycle,
                "open_questions": qs,
                "stall_message": row.stall_message,
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_owned())
}
