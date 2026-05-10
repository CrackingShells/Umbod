//! `wkas show <topic>` — full one-topic snapshot.
//!
//! Renders the STATUS frontmatter, INTENT body, latest HANDOFF +
//! WORKLOG, open questions, and the most recent commits on the
//! topic branch. Read-only; never touches the FSM.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::{Oid, Repository};
use serde_json::json;

use crate::commands::llm::inbox_ack::{
    build_inbox_entry_views, short_entry_id, InboxEntryView,
};
use crate::cycles::{cycle_dir_path, latest_cycle};
use crate::questions::{count_open, parse_questions, Question, QuestionPriority};
use crate::topics::{enumerate_topics, Topic};

/// Number of recent commits on the topic branch to surface.
const RECENT_COMMITS_LIMIT: usize = 10;

/// Run `wkas show <topic>` against `project_root`, writing to stdout.
///
/// Looks up `topic_slug` via [`enumerate_topics`] and aggregates the
/// per-topic artifacts. JSON mode emits a stable shape; human mode
/// produces a labelled section dump.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing);
/// - `topic_slug` does not match any topic on disk;
/// - QUESTIONS.md fails to parse strictly.
pub fn run_show(project_root: &Path, topic_slug: &str, json_mode: bool) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_show_to(project_root, topic_slug, json_mode, &mut stdout)
}

/// Same as [`run_show`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_show`]. Additionally returns I/O errors from `out`.
pub fn run_show_to<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let topic = topics
        .iter()
        .find(|t| t.slug == topic_slug)
        .ok_or_else(|| anyhow!("topic `{topic_slug}` not found under __threads__/"))?;

    let intent_body = fs::read_to_string(&topic.intent_path).unwrap_or_default();
    // Read INBOX as best-effort: a missing or unreadable file degrades
    // to an empty view list rather than failing the whole show. This
    // mirrors the existing best-effort posture for HANDOFF / WORKLOG.
    let inbox_text = fs::read_to_string(&topic.inbox_path).unwrap_or_default();
    let inbox_entries: Vec<InboxEntryView> = build_inbox_entry_views(&inbox_text);
    let last_cycle_n = latest_cycle(topic).ok().flatten();
    let (handoff_text, worklog_text) = match last_cycle_n {
        Some(n) => {
            let dir = cycle_dir_path(topic, n);
            let h = fs::read_to_string(dir.join("HANDOFF.md")).unwrap_or_default();
            let w = fs::read_to_string(dir.join("WORKLOG.md")).unwrap_or_default();
            (h, w)
        }
        None => (String::new(), String::new()),
    };

    let questions = parse_questions(&topic.questions_path)
        .with_context(|| format!("failed to parse `{}`", topic.questions_path.display()))?;
    let open_q = count_open(topic).unwrap_or(0);

    let recent_commits = recent_commits_for(project_root, topic).unwrap_or_default();

    if json_mode {
        let payload = json!({
            "topic": topic.slug,
            "frontmatter": frontmatter_json(topic),
            "intent": intent_body,
            "latest_cycle": last_cycle_n,
            "handoff": handoff_text,
            "worklog": worklog_text,
            "open_questions": open_q,
            "questions": questions
                .iter()
                .map(question_json)
                .collect::<Vec<_>>(),
            "recent_commits": recent_commits
                .iter()
                .map(|c| json!({
                    "oid": c.oid.to_string(),
                    "summary": c.summary,
                }))
                .collect::<Vec<_>>(),
            "inbox": inbox_entries,
        });
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        )?;
    } else {
        let mut buf = String::new();
        buf.push_str(&format!("# topic: {}\n\n", topic.slug));
        buf.push_str("## STATUS frontmatter\n\n");
        buf.push_str(&human_frontmatter(topic));
        buf.push_str("\n## INTENT\n\n");
        buf.push_str(intent_body.trim_end());
        buf.push('\n');

        buf.push_str(&format!(
            "\n## Latest cycle: {}\n\n",
            last_cycle_n.map_or("(none)".to_owned(), |n| format!("cycle-{n:03}")),
        ));
        if !handoff_text.is_empty() {
            buf.push_str("### HANDOFF.md\n\n");
            buf.push_str(handoff_text.trim_end());
            buf.push_str("\n\n");
        }
        if !worklog_text.is_empty() {
            buf.push_str("### WORKLOG.md\n\n");
            buf.push_str(worklog_text.trim_end());
            buf.push_str("\n\n");
        }

        buf.push_str(&format!("## Open questions: {open_q}\n\n"));
        for q in questions.iter().filter(|q| q.is_open()) {
            // Soft open questions get a `[soft]` tag so the PI sees at
            // a glance which questions actually gate the cycle (hard,
            // unmarked) versus which are steering-only (soft).
            let tag = match q.priority {
                QuestionPriority::Hard => "",
                QuestionPriority::Soft => " [soft]",
            };
            buf.push_str(&format!("- {} {}{tag}\n", q.id, q.prompt));
        }
        if open_q == 0 {
            buf.push_str("(none)\n");
        }

        // INBOX section: each entry tagged with its short SHA-256 id so
        // the agent can grep this output for `[ID <hex>` and pass the
        // matching full id back to `wkas inbox-ack --items <id>`. Full
        // 64-char ids live in the JSON view; the human path prints the
        // 7-char prefix to mirror `git log --oneline`.
        buf.push_str(&format!(
            "\n## INBOX entries: {count}\n\n",
            count = inbox_entries.len(),
        ));
        if inbox_entries.is_empty() {
            buf.push_str("(none)\n");
        } else {
            for entry in &inbox_entries {
                let short = short_entry_id(&entry.id);
                buf.push_str(&format!(
                    "- [ID {short}…]  {preview}\n",
                    preview = entry.preview,
                ));
            }
            buf.push_str(
                "\n(pass the full id from `wkas show --json` / `wkas wake --json` \
                 to `wkas inbox-ack --items <id>`)\n",
            );
        }

        buf.push_str(&format!(
            "\n## Recent commits on `topic/{slug}` (up to {RECENT_COMMITS_LIMIT})\n\n",
            slug = topic.slug,
        ));
        if recent_commits.is_empty() {
            buf.push_str("(none — branch missing or no commits)\n");
        } else {
            for c in &recent_commits {
                let short = oid_short(c.oid);
                buf.push_str(&format!("{short}  {summary}\n", summary = c.summary));
            }
        }
        write!(out, "{buf}")?;
    }
    Ok(())
}

/// One commit on the topic branch, captured for both renderers.
struct CommitRow {
    /// Full commit OID.
    oid: Oid,
    /// First line of the commit message.
    summary: String,
}

/// Walk the `topic/<slug>` branch and return up to
/// [`RECENT_COMMITS_LIMIT`] recent commits (newest first).
fn recent_commits_for(project_root: &Path, topic: &Topic) -> Result<Vec<CommitRow>> {
    let repo = Repository::discover(project_root)
        .map_err(|e| anyhow!("could not discover git repo at `{}`: {e}", project_root.display()))?;
    let branch_ref = format!("refs/heads/topic/{}", topic.slug);
    let reference = match repo.find_reference(&branch_ref) {
        Ok(r) => r,
        // EXPLICIT: no topic branch yet — surface as empty list rather
        // than error so `wkas show` works on freshly-init'd topics in
        // exotic test setups.
        Err(_) => return Ok(Vec::new()),
    };
    let commit = reference.peel_to_commit()?;
    let mut walker = repo.revwalk()?;
    walker.push(commit.id())?;
    walker.set_sorting(git2::Sort::TIME)?;

    let mut out: Vec<CommitRow> = Vec::with_capacity(RECENT_COMMITS_LIMIT);
    for oid_res in walker.take(RECENT_COMMITS_LIMIT) {
        let oid = oid_res?;
        let c = repo.find_commit(oid)?;
        // BORROW: `summary()` returns Option<&str>; copy once to own.
        let summary = c.summary().unwrap_or("").to_owned();
        out.push(CommitRow { oid, summary });
    }
    Ok(out)
}

/// Short OID (7 hex chars) for human-readable rows.
fn oid_short(oid: Oid) -> String {
    let s = oid.to_string();
    // INDEX: SHA-1 OIDs are always 40 hex chars; the first 7 is the
    // canonical short form.
    s.get(..7).unwrap_or(&s).to_owned()
}

/// Multi-line, human-readable STATUS frontmatter dump.
fn human_frontmatter(topic: &Topic) -> String {
    let fm = &topic.status;
    let priority = match fm.priority {
        crate::state::Priority::High => "high",
        crate::state::Priority::Normal => "normal",
        crate::state::Priority::Low => "low",
    };
    let cadence = match fm.review_cadence {
        crate::state::ReviewCadence::PerCycle => "per-cycle",
        crate::state::ReviewCadence::OnMilestones => "on-milestones",
    };
    let mut out = String::new();
    out.push_str(&format!("topic: {}\n", fm.topic));
    out.push_str(&format!("state: {}\n", fm.state));
    out.push_str(&format!("priority: {priority}\n"));
    out.push_str(&format!("review_cadence: {cadence}\n"));
    out.push_str(&format!("stall_threshold: {}\n", fm.stall_threshold));
    out.push_str(&format!(
        "escalation_reason: {}\n",
        fm.escalation_reason.as_deref().unwrap_or("-"),
    ));
    out.push_str(&format!(
        "proposed_resolution: {}\n",
        fm.proposed_resolution,
    ));
    out
}

/// JSON-shaped frontmatter object.
fn frontmatter_json(topic: &Topic) -> serde_json::Value {
    let fm = &topic.status;
    let priority = match fm.priority {
        crate::state::Priority::High => "high",
        crate::state::Priority::Normal => "normal",
        crate::state::Priority::Low => "low",
    };
    let cadence = match fm.review_cadence {
        crate::state::ReviewCadence::PerCycle => "per-cycle",
        crate::state::ReviewCadence::OnMilestones => "on-milestones",
    };
    json!({
        "topic": fm.topic,
        "state": format!("{}", fm.state),
        "priority": priority,
        "review_cadence": cadence,
        "stall_threshold": fm.stall_threshold,
        "escalation_reason": fm.escalation_reason,
        "proposed_resolution": fm.proposed_resolution,
    })
}

/// Render one [`Question`] as JSON.
///
/// The `priority` field is surfaced here so the agent can confirm what
/// is on disk for each question (`"soft"` or `"hard"`) — load-bearing
/// for the soft/hard split where soft open questions appear in
/// dashboards but do not gate the topic FSM. Legacy questions parse as
/// [`QuestionPriority::Hard`] so the field is always populated.
fn question_json(q: &Question) -> serde_json::Value {
    let priority_label = match q.priority {
        QuestionPriority::Hard => "hard",
        QuestionPriority::Soft => "soft",
    };
    json!({
        "id": q.id,
        "prompt": q.prompt,
        "asked_cycle": q.asked_cycle,
        "priority": priority_label,
        "answer": q.answer,
        "is_open": q.is_open(),
    })
}
