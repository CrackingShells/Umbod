//! `wkas log <topic> [--cycle N]` — render cycle HANDOFF + WORKLOG.
//!
//! Without `--cycle`, lists every cycle on disk with a one-line
//! summary (taken from the HANDOFF body's first non-empty line).
//! With `--cycle N`, prints the full HANDOFF.md + WORKLOG.md for
//! cycle `N`.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use serde_json::json;

use crate::cycles::{cycle_dir_path, validate_handoff, HandoffFrontmatter};
use crate::topics::{enumerate_topics, Topic};

/// Run `wkas log`, writing to stdout.
///
/// # Errors
///
/// - [`anyhow::Error`] when topic enumeration fails, the topic is not
///   found, or the requested cycle directory does not exist.
pub fn run_log(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    json_mode: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_log_to(project_root, topic_slug, cycle, json_mode, &mut stdout)
}

/// Same as [`run_log`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_log`]. Additionally returns I/O errors from `out`.
pub fn run_log_to<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    cycle: Option<u32>,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let topic = topics
        .iter()
        .find(|t| t.slug == topic_slug)
        .ok_or_else(|| anyhow!("topic `{topic_slug}` not found under __threads__/"))?;

    match cycle {
        Some(n) => render_one(out, topic, n, json_mode),
        None => render_index(out, topic, json_mode),
    }
}

fn render_one<W: std::io::Write>(
    out: &mut W,
    topic: &Topic,
    n: u32,
    json_mode: bool,
) -> Result<()> {
    let dir = cycle_dir_path(topic, n);
    if !dir.is_dir() {
        return Err(anyhow!(
            "cycle `cycle-{n:03}` not found for topic `{}`",
            topic.slug,
        ));
    }
    let handoff_path = dir.join("HANDOFF.md");
    let worklog_path = dir.join("WORKLOG.md");
    let handoff = fs::read_to_string(&handoff_path).unwrap_or_default();
    let worklog = fs::read_to_string(&worklog_path).unwrap_or_default();
    let fm = validate_handoff(&handoff_path).ok();

    if json_mode {
        let payload = json!({
            "topic": topic.slug,
            "cycle": n,
            "handoff": handoff,
            "worklog": worklog,
            "frontmatter": fm.as_ref().map(handoff_fm_json),
        });
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        )?;
    } else {
        writeln!(out, "# {} cycle-{:03}\n", topic.slug, n)?;
        writeln!(out, "## HANDOFF.md\n")?;
        writeln!(out, "{}", handoff.trim_end())?;
        writeln!(out, "\n## WORKLOG.md\n")?;
        writeln!(out, "{}", worklog.trim_end())?;
    }
    Ok(())
}

fn render_index<W: std::io::Write>(out: &mut W, topic: &Topic, json_mode: bool) -> Result<()> {
    let mut cycles: Vec<u32> = match fs::read_dir(&topic.cycles_dir) {
        Ok(it) => it
            .flatten()
            .filter_map(|e| {
                // BORROW: file_name is OsString owned by the iterator.
                e.file_name()
                    .to_str()
                    .and_then(|s| s.strip_prefix("cycle-").map(str::to_owned))
                    .and_then(|n| n.parse::<u32>().ok())
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    cycles.sort_unstable();

    let mut entries: Vec<(u32, Option<HandoffFrontmatter>, String)> = Vec::with_capacity(cycles.len());
    for n in cycles {
        let dir = cycle_dir_path(topic, n);
        let handoff_path = dir.join("HANDOFF.md");
        let fm = validate_handoff(&handoff_path).ok();
        let summary = handoff_first_line_summary(&handoff_path);
        entries.push((n, fm, summary));
    }

    if json_mode {
        let payload: Vec<serde_json::Value> = entries
            .iter()
            .map(|(n, fm, summary)| {
                json!({
                    "cycle": n,
                    "frontmatter": fm.as_ref().map(handoff_fm_json),
                    "summary": summary,
                })
            })
            .collect();
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&json!({
                "topic": topic.slug,
                "cycles": payload,
            }))
            .unwrap_or_else(|_| "{}".to_owned()),
        )?;
    } else {
        writeln!(out, "# {} — cycle index ({} cycles)\n", topic.slug, entries.len())?;
        if entries.is_empty() {
            writeln!(out, "(no cycles yet)")?;
        }
        for (n, fm, summary) in &entries {
            let outcome = fm
                .as_ref()
                .map(|f| outcome_label(f).to_owned())
                .unwrap_or_else(|| "?".to_owned());
            writeln!(out, "cycle-{n:03}  {outcome:<22}  {summary}")?;
        }
    }
    Ok(())
}

fn handoff_first_line_summary(path: &Path) -> String {
    let body = fs::read_to_string(path).unwrap_or_default();
    // Skip frontmatter; first non-empty line *after* the closing fence
    // is the summary. Fall back to the first non-empty line of the
    // whole file if the framing is malformed.
    let mut in_frontmatter = false;
    let mut seen_open = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            if !seen_open {
                seen_open = true;
                in_frontmatter = true;
                continue;
            }
            in_frontmatter = false;
            continue;
        }
        if in_frontmatter {
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            return trimmed.to_owned();
        }
    }
    String::new()
}

fn handoff_fm_json(fm: &HandoffFrontmatter) -> serde_json::Value {
    json!({
        "cycle": fm.cycle,
        "topic": fm.topic,
        "artifacts": fm.artifacts,
        "roadmap_refs": fm.roadmap_refs,
        "next_decision": fm.next_decision,
        "outcome": outcome_label(fm),
    })
}

fn outcome_label(fm: &HandoffFrontmatter) -> &'static str {
    match fm.outcome {
        crate::cli::CycleOutcome::Open => "open",
        crate::cli::CycleOutcome::ProposedResolution => "proposed-resolution",
        crate::cli::CycleOutcome::BlockedOnQuestions => "blocked-on-questions",
        crate::cli::CycleOutcome::Escalated => "escalated",
    }
}
