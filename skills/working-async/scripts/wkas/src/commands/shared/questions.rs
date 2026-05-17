//! `wkas questions [--all | --topic X] [--open | --answered]` —
//! cross-topic question dashboard.
//!
//! Renders a flat listing across topics, one row per question, with
//! columns `topic | Q-ID | prompt | asked-cycle | answer-snippet`.
//!
//! ## Filter resolution
//!
//! - **Topic filter**: `--topic X` restricts to a single topic;
//!   `--all` lists every topic (the default in this implementation
//!   since there is no separate "current" notion at the CLI layer).
//!   The two flags are mutually exclusive at the clap layer.
//! - **Status filter**: `--open` keeps only questions whose `*answer:*`
//!   block is empty (i.e. [`Question::is_open`] returns `true`).
//!   `--answered` keeps only questions whose answer block is
//!   non-empty. Default (neither flag set) is `open` per the leaf spec.
//!   The two flags are mutually exclusive at the clap layer.
//!
//! ## Rendering modes
//!
//! - **Human (default)**: a fixed-width table with state-tier coloring
//!   on the topic column. Empty result yields a one-line "(no
//!   questions match)" banner.
//! - **JSON (`--json`)**: a top-level array of `{topic, id, prompt,
//!   asked_cycle, answer, status}` objects, pretty-printed.

use std::path::Path;

use anyhow::{Context as _, Result};
use serde_json::json;

use crate::commands::pi::style::{Styler, Tier};
use crate::questions::{parse_questions, Question, QuestionPriority};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};

/// One row of the rendered dashboard.
#[derive(Debug, Clone)]
struct Row {
    /// Topic slug.
    slug: String,
    /// Topic state (drives the row's color tier).
    state: TopicState,
    /// The question to render.
    question: Question,
}

impl Row {
    /// `true` iff the underlying question is open.
    fn is_open(&self) -> bool {
        self.question.is_open()
    }
}

/// Run the `wkas questions` dashboard against `project_root`, writing
/// to stdout.
///
/// `topic_filter` is `None` when `--all` is set or no `--topic` was
/// passed. `open` and `answered` are the raw flag values; the filter
/// is normalised inside per the rules in the module header.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or any
/// `QUESTIONS.md` fails strict parsing.
pub fn run_questions(
    project_root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    json_mode: bool,
    no_color: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_questions_to(
        project_root,
        all,
        topic_filter,
        open,
        answered,
        json_mode,
        no_color,
        &mut stdout,
    )
}

/// Same as [`run_questions`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_questions`]. Additionally returns I/O errors from `out`.
#[allow(clippy::too_many_arguments)]
pub fn run_questions_to<W: std::io::Write>(
    project_root: &Path,
    _all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    json_mode: bool,
    no_color: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;

    let mut rows: Vec<Row> = Vec::new();
    for topic in &topics {
        if let Some(slug) = topic_filter {
            if topic.slug != slug {
                continue;
            }
        }
        let qs = parse_questions(&topic.questions_path).with_context(|| {
            format!(
                "failed to parse QUESTIONS.md for topic `{}`",
                topic.slug,
            )
        })?;
        for q in qs {
            rows.push(build_row(topic, q));
        }
    }

    let status_filter = resolve_status_filter(open, answered);
    let filtered: Vec<Row> = rows
        .into_iter()
        .filter(|r| status_filter.matches(r))
        .collect();

    if json_mode {
        writeln!(out, "{}", render_json(&filtered))?;
    } else {
        let styler = Styler::new(no_color);
        let rendered = render_human(&filtered, &styler);
        write!(out, "{rendered}")?;
    }
    Ok(())
}

/// Resolved status filter. The clap layer guarantees `open` and
/// `answered` cannot both be true.
// EXHAUSTIVE: three possible filter buckets exist by construction
// (open-only / answered-only / both — i.e. no status restriction).
// Adding a fourth (e.g. "stale: open for > N cycles") is a
// protocol-visible addition, not a forward-compat hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFilter {
    /// Default — open questions only.
    OpenOnly,
    /// `--answered` — answered questions only.
    AnsweredOnly,
    /// Both `--open` and `--answered` (currently rejected by clap, but
    /// the variant exists so a future "no filter" mode can be wired
    /// without churn).
    Both,
}

impl StatusFilter {
    /// Does this filter accept `row`?
    const fn matches(self, row: &Row) -> bool {
        match self {
            Self::OpenOnly => row.question.answer.is_none(),
            Self::AnsweredOnly => row.question.answer.is_some(),
            Self::Both => true,
        }
    }
}

/// Apply the leaf's "default = open" rule.
const fn resolve_status_filter(open: bool, answered: bool) -> StatusFilter {
    match (open, answered) {
        // EXPLICIT: `(true, true)` cannot occur because clap declares
        // `--open` and `--answered` mutually exclusive. We still cover
        // it so the match is exhaustive without an `_` arm — keeping
        // future flag additions visible at compile time.
        (true, true) => StatusFilter::Both,
        (false, true) => StatusFilter::AnsweredOnly,
        // Default branch: neither flag, or `--open`. Both are "open only".
        (true, false) | (false, false) => StatusFilter::OpenOnly,
    }
}

fn build_row(topic: &Topic, question: Question) -> Row {
    Row {
        slug: topic.slug.clone(),
        state: topic.status.state,
        question,
    }
}

// ---------------------------------------------------------------------------
// Rendering — human
// ---------------------------------------------------------------------------

/// Truncate `s` to at most `max_chars` characters, appending `…` when
/// truncation occurred. Operates on character boundaries to stay
/// UTF-8-safe even for multi-byte text.
fn snippet(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim().replace('\n', " ");
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed;
    }
    // BORROW: take the first `max_chars - 1` characters as a borrowed
    // iterator, then materialise into an owned String with the ellipsis
    // appended.
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn tier_for(state: TopicState) -> Tier {
    match state {
        TopicState::Active => Tier::Active,
        TopicState::NeedsPiReview => Tier::Warn,
        TopicState::Blocked | TopicState::Stalled => Tier::Bad,
        TopicState::Paused | TopicState::Closed => Tier::Muted,
    }
}

fn render_human(rows: &[Row], styler: &Styler) -> String {
    let mut out = String::new();
    if rows.is_empty() {
        out.push_str("(no questions match the filter)\n");
        return out;
    }
    // Column widths derived from the data so the table stays readable
    // without external `tabwriter` machinery. Minimum widths match the
    // header labels.
    let topic_w = rows
        .iter()
        .map(|r| r.slug.chars().count())
        .max()
        .unwrap_or(0)
        .max("topic".len());
    let id_w = rows
        .iter()
        .map(|r| r.question.id.chars().count())
        .max()
        .unwrap_or(0)
        .max("id".len());
    let prompt_w = 50usize;
    let cycle_w = "asked".len().max(
        rows.iter()
            .map(|r| r.question.asked_cycle.map_or(1, |n| format!("{n}").len()))
            .max()
            .unwrap_or(1),
    );

    out.push_str(&format!(
        "{topic:<topic_w$}  {id:<id_w$}  {prompt:<prompt_w$}  {cycle:<cycle_w$}  answer\n",
        topic = "topic",
        id = "id",
        prompt = "prompt",
        cycle = "asked",
    ));
    for row in rows {
        let topic_cell = format!("{:<topic_w$}", row.slug);
        let id_cell = format!("{:<id_w$}", row.question.id);
        // Soft questions get a leading `[soft] ` marker on the prompt
        // so the PI can distinguish steering questions from blocking
        // ones at a glance. Hard is the default and prints unmarked.
        let prompt_text = match row.question.priority {
            QuestionPriority::Hard => snippet(&row.question.prompt, prompt_w),
            QuestionPriority::Soft => snippet(
                &format!("[soft] {prompt}", prompt = row.question.prompt),
                prompt_w,
            ),
        };
        let prompt_cell = format!("{prompt_text:<prompt_w$}");
        let cycle_cell = format!(
            "{:<cycle_w$}",
            row.question
                .asked_cycle
                .map_or_else(|| "-".to_owned(), |n| format!("{n}")),
        );
        let answer_cell = match &row.question.answer {
            Some(a) => snippet(a, 60),
            None => "(open)".to_owned(),
        };
        out.push_str(&format!(
            "{topic}  {id}  {prompt}  {cycle}  {answer}\n",
            topic = styler.paint(tier_for(row.state), &topic_cell),
            id = id_cell,
            prompt = prompt_cell,
            cycle = cycle_cell,
            answer = answer_cell,
        ));
    }
    out.push_str(&format!("\n({n} question{s})\n",
        n = rows.len(),
        s = if rows.len() == 1 { "" } else { "s" },
    ));
    out
}

// ---------------------------------------------------------------------------
// Rendering — JSON
// ---------------------------------------------------------------------------

fn render_json(rows: &[Row]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            // `priority` is always populated (legacy questions resolve
            // to "hard" via the parser default) so consumers can rely
            // on the field being present in every row.
            let priority_label = match r.question.priority {
                QuestionPriority::Hard => "hard",
                QuestionPriority::Soft => "soft",
            };
            json!({
                "topic": r.slug,
                "topic_state": format!("{}", r.state),
                "id": r.question.id,
                "prompt": r.question.prompt,
                "asked_cycle": r.question.asked_cycle,
                "priority": priority_label,
                "answer": r.question.answer,
                "status": if r.is_open() { "open" } else { "answered" },
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_owned())
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn snippet_keeps_short_strings_intact() {
        assert_eq!(snippet("abc", 10), "abc");
    }

    #[test]
    fn snippet_truncates_with_ellipsis() {
        let s = snippet("the quick brown fox", 8);
        assert_eq!(s, "the qui…");
    }

    #[test]
    fn snippet_collapses_newlines_to_spaces() {
        let s = snippet("line one\nline two", 50);
        assert_eq!(s, "line one line two");
    }

    #[test]
    fn resolve_status_filter_default_is_open_only() {
        assert_eq!(resolve_status_filter(false, false), StatusFilter::OpenOnly);
    }

    #[test]
    fn resolve_status_filter_open_alone_is_open_only() {
        assert_eq!(resolve_status_filter(true, false), StatusFilter::OpenOnly);
    }

    #[test]
    fn resolve_status_filter_answered_alone_is_answered_only() {
        assert_eq!(resolve_status_filter(false, true), StatusFilter::AnsweredOnly);
    }
}
