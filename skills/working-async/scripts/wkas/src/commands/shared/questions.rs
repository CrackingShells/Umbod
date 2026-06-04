//! `wkas questions [--all | --topic X] [--open | --answered]` —
//! cross-topic question dashboard.
//!
//! Renders either the **digest** view (bare invocation, no read filter
//! set) or a flat **table** view (any read filter set).
//!
//! ## Render dispatch
//!
//! - **No read filter** (`--all`, `--topic`, `--open`, `--answered` all
//!   unset) → **digest** — per-topic grouping, latest `next_decision`
//!   from `HANDOFF.md`, stall reminder, open-only questions.
//! - **Any read filter set** → **flat table** — one row per question
//!   with `topic | Q-ID | prompt | asked-cycle | answer-snippet`.
//!
//! ## Filter resolution (table mode)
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
//! - **Human (default)**: coloured topic headers (digest) or a
//!   fixed-width table (filtered). Empty result yields a one-line
//!   banner.
//! - **JSON (`--json`)**: digest → top-level array of per-topic objects
//!   `{topic, state, next_decision, latest_cycle, open_questions,
//!   stall_message}`; table → array of `{topic, id, prompt,
//!   asked_cycle, answer, status}` objects. Both pretty-printed.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use chrono::Utc;
use git2::Repository;
use serde_json::json;

use crate::commands::pi::style::{Styler, Tier};
use crate::commands::shared::map_questions_error;
use crate::cycles::{cycle_dir_path, latest_cycle, validate_handoff, HandoffFrontmatter};
use crate::git_ops::assert_head_on_main;
use crate::questions::{parse_questions, set_answer, AnswerMode, Question, QuestionPriority};
use crate::state::TopicState;
use crate::topics::{enumerate_topics, Topic};
use crate::ux::error::WkasError;
use crate::ux::json::render_summary;

// ---------------------------------------------------------------------------
// Digest view (bare `wkas questions`)
// ---------------------------------------------------------------------------

/// Per-topic aggregate rendered by the digest (bare `wkas questions`).
#[derive(Debug, Clone)]
struct DigestRow {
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

/// Build one [`DigestRow`] for `topic`.
///
/// Reuses `cycles::{latest_cycle, cycle_dir_path, validate_handoff}`
/// and `questions::parse_questions` exactly as the former `asks.rs` did.
fn build_digest_row(topic: &Topic) -> Result<DigestRow> {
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

    Ok(DigestRow {
        slug: topic.slug.clone(),
        state: topic.status.state,
        next_decision,
        latest_cycle: last_cycle_n,
        open_questions,
        stall_message,
    })
}

fn render_digest_human(rows: &[DigestRow], styler: &Styler) -> String {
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

fn render_digest_json(rows: &[DigestRow]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let qs: Vec<serde_json::Value> = row
                .open_questions
                .iter()
                .map(|q| {
                    // EXHAUSTIVE: priority label covers all variants —
                    // hard (unmarked, blocking) and soft (steering,
                    // non-blocking). Adding a third variant is a
                    // deliberate protocol change, not a hook.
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

// ---------------------------------------------------------------------------
// Table view (filtered `wkas questions`)
// ---------------------------------------------------------------------------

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
/// When `answer.is_some()` the write branch is taken (see
/// [`run_questions_to`] for details).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when topic enumeration fails or any
/// `QUESTIONS.md` fails strict parsing.
#[allow(clippy::too_many_arguments)]
pub fn run_questions(
    project_root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    id: Option<&str>,
    answer: Option<&str>,
    overwrite: bool,
    append: bool,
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
        id,
        answer,
        overwrite,
        append,
        json_mode,
        no_color,
        &mut stdout,
    )
}

/// Same as [`run_questions`] but writes into the supplied writer.
///
/// ## Write-mode dispatch
///
/// When `answer.is_some()` the write branch is taken first (before
/// any read rendering): validates the id shape, checks the main-branch
/// gate, resolves the topic, maps `(overwrite, append)` to an
/// [`crate::questions::AnswerMode`], calls
/// [`crate::questions::set_answer`], and emits a success summary.
///
/// ## Read-mode dispatch
///
/// When no read filter is active (`!all && topic_filter.is_none() &&
/// !open && !answered`) the function renders the **digest**
/// (per-topic grouping, `next_decision`, stall reminder, open-only
/// questions). Otherwise it renders the flat
/// **table** with the supplied filters applied.
///
/// # Errors
///
/// See [`run_questions`]. Additionally returns I/O errors from `out`.
#[allow(clippy::too_many_arguments)]
pub fn run_questions_to<W: std::io::Write>(
    project_root: &Path,
    all: bool,
    topic_filter: Option<&str>,
    open: bool,
    answered: bool,
    id: Option<&str>,
    answer: Option<&str>,
    overwrite: bool,
    append: bool,
    json_mode: bool,
    no_color: bool,
    out: &mut W,
) -> Result<()> {
    // -----------------------------------------------------------------------
    // Write mode: --answer present → answer the question in place BEFORE
    // any read rendering.
    // -----------------------------------------------------------------------
    if let Some(answer_text) = answer {
        // Both --topic and --id are required by clap when --answer is
        // set, so these unwraps are guaranteed by the CLI layer.
        let topic_slug = topic_filter.expect("--topic required with --answer (clap enforces)");
        let q_id = id.expect("--id required with --answer (clap enforces)");

        // Validate --id shape: must match Q-NNN (Q- prefix + digits).
        let id_valid = q_id.strip_prefix("Q-").map_or(false, |rest| {
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
        });
        if !id_valid {
            return Err(anyhow!(WkasError::InvalidArgument(format!(
                "invalid question id '{q_id}': expected Q-NNN"
            ))));
        }

        // Reject empty --answer text.
        if answer_text.trim().is_empty() {
            return Err(anyhow!(WkasError::InvalidArgument(
                "--answer text must not be empty".to_owned()
            )));
        }

        // Branch-alignment gate: PI signaling lands on main.
        let repo = Repository::open(project_root).with_context(|| {
            format!("failed to open git repo at `{}`", project_root.display())
        })?;
        assert_head_on_main(&repo)?;

        // Resolve the topic via enumerate_topics.
        let topics = enumerate_topics(project_root).with_context(|| {
            format!(
                "failed to enumerate topics under `{}`",
                project_root.display()
            )
        })?;
        let resolved = topics.iter().find(|t| t.slug == topic_slug).ok_or_else(|| {
            anyhow!(WkasError::NotFound(format!(
                "topic '{topic_slug}' not found under __threads__/"
            )))
        })?;

        // Determine AnswerMode from flags + question state.
        // Parse questions first to learn whether the target Q is open.
        // Map parse errors (malformed file) through the stable taxonomy so
        // callers see E_SCHEMA / E_IO rather than the raw parser message.
        let _qs = parse_questions(&resolved.questions_path)
            .map_err(|e| anyhow!(map_questions_error(topic_slug, e)))?;

        // If the file is empty/absent (qs is empty) and the id doesn't
        // exist, QuestionNotFound is surfaced by set_answer; fall through.
        let mode = if overwrite {
            AnswerMode::Overwrite
        } else if append {
            AnswerMode::Append
        } else {
            // FillOpen: set_answer will refuse if already answered.
            AnswerMode::FillOpen
        };

        let today = Utc::now().format("%Y-%m-%d").to_string();

        set_answer(
            &resolved.questions_path,
            q_id,
            answer_text,
            mode,
            &today,
        )
        .map_err(|e| anyhow!(map_questions_error(topic_slug, e)))?;

        let verb_object = format!("questions topic {topic_slug} {q_id}");
        let details_human = format!("{q_id} answered (open → answered)");
        let details_json = json!({
            "topic": topic_slug,
            "id": q_id,
            "transition": "open → answered",
            "path": resolved.questions_path.display().to_string(),
        });
        writeln!(
            out,
            "{}",
            render_summary("questions", Some(topic_slug), &verb_object, &details_human, details_json, json_mode),
        )?;
        return Ok(());
    }

    // EXPLICIT: when no read filter is set we render the digest view
    // (per-topic grouping + next_decision). Any filter → flat table.
    // This matches the "digest is the default" decision locked in the
    // approved plan (Part A, §Behavior).
    let digest_mode = !all && topic_filter.is_none() && !open && !answered;

    if digest_mode {
        let topics = enumerate_topics(project_root).with_context(|| {
            format!(
                "failed to enumerate topics under `{}`",
                project_root.display()
            )
        })?;
        let mut digest_rows: Vec<DigestRow> = Vec::with_capacity(topics.len());
        for topic in &topics {
            digest_rows.push(build_digest_row(topic)?);
        }
        if json_mode {
            writeln!(out, "{}", render_digest_json(&digest_rows))?;
        } else {
            let styler = Styler::new(no_color);
            let rendered = render_digest_human(&digest_rows, &styler);
            write!(out, "{rendered}")?;
        }
        return Ok(());
    }

    // Table / filtered mode.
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
