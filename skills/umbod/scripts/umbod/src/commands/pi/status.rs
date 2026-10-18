//! `umbod status` — the morning-coffee per-topic dashboard.
//!
//! Renders one row per topic with: state, priority, last-cycle outcome,
//! open-question count, escalation flag, age since the most recent PI
//! signal, and the stall-counter status (coloured words at threshold-1
//! and threshold — never a glyph). Also surfaces a cross-topic
//! cycle advisory (see [`StatusView::orphan_advisories`]): one line of
//! git facts for a topic whose latest on-disk cycle is open, or is
//! finalized but lacks its `cycle/<slug>/<NNN>` tag.
//!
//! Pure read-side. The handler does not mutate STATUS.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use anyhow::Result;
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::{
    cycle_dir_path, cycle_seal, latest_cycle, short_oid, validate_handoff, CycleSeal, HandoffFrontmatter,
};
use crate::git_ops::cycle_tag_name;
use crate::questions::count_open;
use crate::state::{read_stall_counter, Priority, ReviewCadence, StatusFrontmatter, TopicState};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// StatusView — single source of truth for all three output modes
// ---------------------------------------------------------------------------

/// Optional STATUS frontmatter dump, included under `--detailed`.
///
/// Field names and ordering match the legacy `topic_frontmatter_dump` output
/// so the JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct StatusFrontmatterView {
    /// Topic slug from the STATUS file.
    pub topic: String,
    /// Current FSM state (kebab-case, e.g. `"active"`).
    pub state: String,
    /// Priority level (`"high"` / `"normal"` / `"low"`).
    pub priority: String,
    /// Review cadence (`"per-cycle"` / `"on-milestones"`).
    pub review_cadence: String,
    /// Stall threshold from STATUS.
    pub stall_threshold: u32,
    /// LLM-set escalation reason; `null` when absent.
    pub escalation_reason: Option<String>,
    /// Whether the cycle proposes a resolution awaiting PI review.
    pub proposed_resolution: bool,
}

/// One row in the status dashboard, fully serialisable.
///
/// The `topic` + `slug` dual mirrors the contract locked by the existing
/// `cmd_dashboard.rs` JSON tests.
#[derive(Debug, Clone, Serialize)]
pub struct StatusRowView {
    /// Topic slug (also under `slug` for API homogeneity).
    pub topic: String,
    /// Topic slug (duplicate of `topic`; present since the cmd_ux_polish spec).
    pub slug: String,
    /// Current FSM state (kebab-case).
    pub state: String,
    /// Priority label.
    pub priority: String,
    /// Last-cycle outcome (lowercase-kebab), or `null` when no cycles yet.
    pub last_outcome: Option<String>,
    /// Number of currently open questions.
    pub open_questions: usize,
    /// `true` when STATUS has a non-empty `escalation_reason`.
    pub escalated: bool,
    /// Days since the last PI-touch on any of the four PI files; `null`
    /// when none of the files yields a mtime.
    pub age_days: Option<u64>,
    /// Stall-counter value.
    pub stall_counter: u32,
    /// Stall threshold from STATUS.
    pub stall_threshold: u32,
    /// Optional STATUS frontmatter dump; `null` unless `--detailed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frontmatter: Option<StatusFrontmatterView>,
}

/// Complete typed view of the `umbod status` dashboard.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view.rows)` — the
///   top-level JSON contract stays a plain array of rows (see
///   [`run_status_to_writer`]); `orphan_advisories` is a human/LLM-only
///   presentation addition and is not part of the JSON wire shape.
/// - `--format human`: [`StatusView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`StatusView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    /// One row per topic, in enumeration order.
    pub rows: Vec<StatusRowView>,
    /// Cross-topic cycle advisories: one line of git facts per topic
    /// whose latest on-disk `cycles/cycle-NNN/` dir is open (no close
    /// commit, no tag) or is finalized but lacks its
    /// `cycle/<slug>/<NNN>` tag (see [`crate::cycles::cycle_seal`]).
    /// Empty when no topic has either, or when no git repository is
    /// discoverable (best-effort: a missing repo is not fatal for
    /// `status`).
    pub orphan_advisories: Vec<String>,
}

impl StatusView {
    /// Derive the presentation [`Document`] consumed by human and LLM renderers.
    ///
    /// The JSON shape is never altered here — only the view data is
    /// re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let mut doc = Document::new(None);

        if self.rows.is_empty() {
            doc.push(Block::Empty("(no topics under __threads__/)".to_owned()));
            return doc;
        }

        // Column headers match what the old render_status_human printed and
        // what cmd_dashboard.rs asserts (`topic`, `state`, `priority`,
        // `open-Qs`, `stall`).
        let headers = vec![
            "topic".to_owned(),
            "state".to_owned(),
            "priority".to_owned(),
            "last-outcome".to_owned(),
            "open-Qs".to_owned(),
            "escalated".to_owned(),
            "age(days)".to_owned(),
            "stall".to_owned(),
        ];

        let rows: Vec<Vec<Field>> = self
            .rows
            .iter()
            .map(|row| {
                // State column — hued via Field::State.
                let state_typed = serde_json::from_value::<TopicState>(
                    serde_json::Value::String(row.state.clone()),
                )
                .unwrap_or(TopicState::Active);

                // Stall column — severity-coloured ordinal word (canon Ch.1).
                let stall_field = stall_field(row);

                // Priority column.
                let priority_typed = match row.priority.as_str() {
                    "high" => Priority::High,
                    "low" => Priority::Low,
                    _ => Priority::Normal,
                };

                // escalated column — severity-coloured "yes" (Bad) or plain "no".
                let escalated_field = if row.escalated {
                    Field::Severity {
                        text: "yes".to_owned(),
                        severity: Severity::Bad,
                    }
                } else {
                    Field::Severity {
                        text: "no".to_owned(),
                        severity: Severity::Info,
                    }
                };

                // age column.
                let age_str = row.age_days.map_or_else(|| "-".to_owned(), |d| d.to_string());

                vec![
                    Field::Id(row.slug.clone()),
                    Field::State(state_typed),
                    Field::Priority(priority_typed),
                    Field::Outcome(
                        row.last_outcome.clone().unwrap_or_else(|| "-".to_owned()),
                    ),
                    // CAST: `open_questions` is `usize`; widening to `u64` is
                    // safe — question counts are small non-negative integers.
                    Field::Count(row.open_questions as u64),
                    escalated_field,
                    Field::Plain(age_str),
                    stall_field,
                ]
            })
            .collect();

        doc.push(Block::Table {
            headers,
            rows,
            // Defensive cap: no status column is currently free-text-long,
            // but this keeps the table bounded if that ever changes.
            max_col_width: Some(HumanRenderer::DEFAULT_MAX_COL_WIDTH),
        });

        // Detailed frontmatter blocks (one KeyValues section per row that has it).
        for row in &self.rows {
            if let Some(fm) = &row.frontmatter {
                let cadence = fm.review_cadence.clone();
                let priority_typed = match fm.priority.as_str() {
                    "high" => Priority::High,
                    "low" => Priority::Low,
                    _ => Priority::Normal,
                };
                let state_typed = serde_json::from_value::<TopicState>(
                    serde_json::Value::String(fm.state.clone()),
                )
                .unwrap_or(TopicState::Active);

                let kv: Vec<(String, Field)> = vec![
                    ("topic".to_owned(), Field::Id(fm.topic.clone())),
                    ("state".to_owned(), Field::State(state_typed)),
                    ("priority".to_owned(), Field::Priority(priority_typed)),
                    ("review_cadence".to_owned(), Field::Plain(cadence)),
                    (
                        "stall_threshold".to_owned(),
                        // CAST: `stall_threshold` is `u32`; widening to `u64`
                        // is safe — threshold is a small positive integer.
                        Field::Count(u64::from(fm.stall_threshold)),
                    ),
                    (
                        "escalation_reason".to_owned(),
                        Field::Plain(
                            fm.escalation_reason.as_deref().unwrap_or("-").to_owned(),
                        ),
                    ),
                    (
                        "proposed_resolution".to_owned(),
                        Field::Plain(fm.proposed_resolution.to_string()),
                    ),
                ];
                doc.push(Block::KeyValues(kv));
            }
        }

        // Cross-topic orphan-cycle advisories, one paragraph per topic
        // with an untagged latest on-disk cycle.
        for advisory in &self.orphan_advisories {
            doc.push(Block::Paragraph(advisory.clone()));
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Run entry points
// ---------------------------------------------------------------------------

/// Run `umbod status` on `project_root`, writing to stdout.
///
/// `detailed` toggles the optional STATUS-frontmatter dump under each
/// row in human and LLM modes, and adds `frontmatter` fields in JSON mode.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` cannot be enumerated;
/// - any topic's STATUS / QUESTIONS file fails to parse.
pub fn run_status(
    project_root: &Path,
    detailed: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_status_to(project_root, detailed, mode, color, &mut std::io::stdout().lock())
}

/// Writer-aware implementation of `umbod status`.
///
/// Accepts an explicit [`OutputMode`] and [`ColorConfig`] plus any
/// [`std::io::Write`] sink. This is the single public writer entry
/// point used by integration tests (all three output modes) and by
/// [`run_status`] (stdout path).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` cannot be enumerated;
/// - any topic's STATUS / QUESTIONS file fails to parse;
/// - writing to `out` fails.
pub fn run_status_to<W: std::io::Write>(
    project_root: &Path,
    detailed: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    run_status_to_writer(project_root, detailed, mode, color, out)
}

/// Internal implementation shared by all public entry points.
fn run_status_to_writer<W: std::io::Write>(
    project_root: &Path,
    detailed: bool,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let view = build_status_view(project_root, detailed)?;

    match mode {
        OutputMode::Json => {
            // Serialize as an array of row objects (not the wrapper struct)
            // to preserve the existing JSON contract (`[{...}, ...]`).
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view.rows)
                    .unwrap_or_else(|_| "[]".to_owned()),
            )?;
        }
        OutputMode::Human => {
            let doc = view.to_document();
            let rendered = HumanRenderer::new(color).render(&doc);
            write!(out, "{rendered}")?;
        }
        OutputMode::Llm => {
            let doc = view.to_document();
            let rendered = LlmRenderer::new().render(&doc);
            write!(out, "{rendered}")?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Data gathering
// ---------------------------------------------------------------------------

/// Build a [`StatusView`] by aggregating all per-topic data.
///
/// # Errors
///
/// See [`run_status`].
fn build_status_view(project_root: &Path, detailed: bool) -> Result<StatusView> {
    // EXPLICIT: `.map_err(UmbodError::from)` — a bare `?` here would
    // resolve anyhow's blanket `From<E> for anyhow::Error` and silently
    // preserve the untyped E_INTERNAL/15 fallback for a missing
    // `__threads__/` (E_NOTFOUND/4) or a permission failure mid-walk
    // (E_IO/6). This is the mapping that closes the silent
    // `umbod status` I/O gap this leaf exists for.
    let topics = enumerate_topics(project_root).map_err(UmbodError::from)?;

    let now = SystemTime::now();
    let mut rows: Vec<StatusRowView> = Vec::with_capacity(topics.len());
    for topic in &topics {
        rows.push(build_row_view(topic, now, detailed)?);
    }

    // Best-effort repository handle for the orphan-cycle advisory. A
    // missing git repo is not fatal for `status` — the advisory list
    // simply collapses to empty.
    let repo = Repository::discover(project_root).ok();
    let orphan_advisories = repo.map_or_else(Vec::new, |repo| build_orphan_advisories(&topics, &repo));

    Ok(StatusView { rows, orphan_advisories })
}

/// Build one fact-only advisory line per topic whose latest on-disk
/// cycle is open, finalized without its tag, or committed without a
/// close commit.
///
/// The text states the cycle, the commit OID and the tag name; it never
/// prescribes a command or flag. Failures from [`cycle_seal`] degrade to
/// "no advisory for this topic" rather than a hard error — `status` is
/// a best-effort dashboard.
fn build_orphan_advisories(topics: &[Topic], repo: &Repository) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for topic in topics {
        let Ok(Some(n)) = latest_cycle(topic) else {
            continue;
        };
        let Ok(seal) = cycle_seal(topic, repo, n) else {
            continue;
        };
        let slug = &topic.slug;
        let tag = cycle_tag_name(slug, n);
        // EXHAUSTIVE: every seal variant maps to at most one advisory;
        // a tagged finalized cycle is healthy and yields none.
        match seal {
            CycleSeal::Open => out.push(format!(
                "{slug} cycle-{n:03} is open: no close commit and no tag {tag}"
            )),
            CycleSeal::Finalized { tagged: true, .. } => {}
            CycleSeal::Finalized { tagged: false, close_commit } => {
                let at = close_commit.map_or_else(String::new, |oid| format!(" at {}", short_oid(oid)));
                out.push(format!(
                    "{slug} cycle-{n:03} is finalized{at} but tag {tag} is absent; \
                     tags are not pushed by default"
                ));
            }
            CycleSeal::CommittedUnsealed => out.push(format!(
                "{slug} cycle-{n:03} has HANDOFF.md and ARTIFACTS.md committed but no close \
                 commit and no tag {tag}"
            )),
        }
    }
    out
}

/// Build one [`StatusRowView`] for `topic`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when status parsing fails.
fn build_row_view(topic: &Topic, now: SystemTime, detailed: bool) -> Result<StatusRowView> {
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

    let fm = &topic.status;
    let state_str = format!("{}", fm.state);
    let priority_str = priority_label(fm.priority).to_owned();

    let frontmatter = if detailed {
        Some(build_frontmatter_view(fm))
    } else {
        None
    };

    Ok(StatusRowView {
        topic: topic.slug.clone(),
        slug: topic.slug.clone(),
        state: state_str,
        priority: priority_str,
        last_outcome,
        open_questions,
        escalated,
        age_days,
        stall_counter,
        stall_threshold,
        frontmatter,
    })
}

/// Convert a topic's [`StatusFrontmatter`] into a [`StatusFrontmatterView`].
fn build_frontmatter_view(fm: &StatusFrontmatter) -> StatusFrontmatterView {
    let cadence = match fm.review_cadence {
        ReviewCadence::PerCycle => "per-cycle",
        ReviewCadence::OnMilestones => "on-milestones",
    };
    StatusFrontmatterView {
        topic: fm.topic.clone(),
        state: format!("{}", fm.state),
        priority: priority_label(fm.priority).to_owned(),
        review_cadence: cadence.to_owned(),
        stall_threshold: fm.stall_threshold,
        escalation_reason: fm.escalation_reason.clone(),
        proposed_resolution: fm.proposed_resolution,
    }
}

// ---------------------------------------------------------------------------
// Stall column — severity-coloured ordinal word (canon: never a glyph)
// ---------------------------------------------------------------------------

/// Stall-counter [`Field`] with canonical severity colouring.
///
/// The canon (Ch.1) retires `⚠`/`✗` glyphs in favour of ordinal words
/// carrying colour:
/// - calm: `"<c>/<t>"` — [`Severity::Info`] (plain, no colour wrap)
/// - threshold-1: `"<c>/<t> near-stall"` — [`Severity::Warn`] (yellow)
/// - threshold: `"<c>/<t> stalled"` — [`Severity::Bad`] (red)
fn stall_field(row: &StatusRowView) -> Field {
    let base = format!("{}/{}", row.stall_counter, row.stall_threshold);
    if row.state == "stalled" && row.stall_counter >= row.stall_threshold {
        Field::Severity {
            text: format!("{base} stalled"),
            severity: Severity::Bad,
        }
    } else if row.stall_threshold > 0 && row.stall_counter + 1 == row.stall_threshold {
        Field::Severity {
            text: format!("{base} near-stall"),
            severity: Severity::Warn,
        }
    } else {
        Field::Severity {
            text: base,
            severity: Severity::Info,
        }
    }
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// Compute the age in whole days since the most recent PI-file mtime.
///
/// Returns `None` when none of the four PI files yields a mtime.
///
/// `pub(crate)` so [`crate::commands::list`] can reuse it for the
/// `idle(days)` column instead of duplicating the mtime-scan logic —
/// see that module's Gotcha on NOT reusing `build_row_view` wholesale.
pub(crate) fn compute_age_days(topic: &Topic, now: SystemTime) -> Option<u64> {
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
fn priority_label(p: Priority) -> &'static str {
    match p {
        Priority::High => "high",
        Priority::Normal => "normal",
        Priority::Low => "low",
    }
}
