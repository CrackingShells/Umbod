//! `umbod show <topic>` — full one-topic snapshot.
//!
//! Renders the STATUS frontmatter, INTENT body, latest HANDOFF +
//! WORKLOG, open questions, and the most recent commits on the
//! topic branch. Read-only; never touches the FSM.
//!
//! ## Architecture
//!
//! One [`ShowView`] is the single data source for all three output
//! modes: JSON serialises it directly via `serde`, human and LLM
//! faces are derived from [`ShowView::to_document`] and passed to
//! [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Result};
use git2::{Oid, Repository};
use serde::Serialize;

use crate::cli::OutputMode;
use crate::commands::llm::inbox_ack::{
    build_inbox_entry_views, short_entry_id, InboxEntryView,
};
use crate::cycles::{cycle_dir_path, latest_cycle};
use crate::questions::{count_open, parse_questions, Question};
use crate::state::{Priority, ReviewCadence, TopicState};
use crate::topics::{load_topic, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::render::doc::{Block, Document, Field};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

/// Number of recent commits on the topic branch to surface.
const RECENT_COMMITS_LIMIT: usize = 10;

// ---------------------------------------------------------------------------
// ShowView — the single source of truth
// ---------------------------------------------------------------------------

/// JSON-serialisable frontmatter sub-object inside [`ShowView`].
///
/// Mirrors the keys that the previous `json!{…}` payload produced for
/// the `"frontmatter"` object so the JSON schema is byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct ShowFrontmatter {
    /// Topic slug (duplicated here for self-contained JSON consumers).
    pub topic: String,
    /// Current FSM state (kebab-case string e.g. `"active"`).
    pub state: String,
    /// Priority level (`"high"` / `"normal"` / `"low"`).
    pub priority: String,
    /// Review cadence (`"per-cycle"` / `"on-milestones"`).
    pub review_cadence: String,
    /// Stall threshold (cycle-done count before the stall brake fires).
    pub stall_threshold: u32,
    /// LLM-set escalation reason, `null` when absent.
    pub escalation_reason: Option<String>,
    /// Whether the cycle proposes a resolution awaiting PI review.
    pub proposed_resolution: bool,
}

/// JSON-serialisable question row inside [`ShowView`].
///
/// Field names and ordering match the previous `question_json` helper
/// exactly so the JSON contract test remains byte-stable.
#[derive(Debug, Clone, Serialize)]
pub struct ShowQuestion {
    /// Question ID (e.g. `"Q-001"`).
    pub id: String,
    /// Full question prompt.
    pub prompt: String,
    /// Cycle in which the question was asked, `null` when absent.
    pub asked_cycle: Option<u32>,
    /// Priority label — `"hard"` or `"soft"`.
    pub priority: String,
    /// Answer text, `null` when open.
    pub answer: Option<String>,
    /// Whether the question is currently open (answer absent or whitespace).
    ///
    /// Kept for JSON backward compatibility, but lossy at the 3-way
    /// status: a dismissed-but-unanswered question and an
    /// answered-then-dismissed question both serialise `is_open: false`
    /// here indistinguishably. See the `status` field below for the
    /// disambiguated form.
    pub is_open: bool,
    /// Full 3-valued status label (`"open"` / `"answered"` /
    /// `"dismissed"`) — see [`crate::questions::QuestionStatus::label`],
    /// the sole mint point for this string.
    pub status: String,
}

/// JSON-serialisable commit row inside [`ShowView`].
#[derive(Debug, Clone, Serialize)]
pub struct ShowCommit {
    /// Full 40-char OID hex.
    pub oid: String,
    /// First line of the commit message.
    pub summary: String,
}

/// Complete, typed view of a `umbod show` result.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`ShowView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`ShowView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
pub struct ShowView {
    /// Topic slug.
    pub topic: String,
    /// Structured STATUS frontmatter.
    pub frontmatter: ShowFrontmatter,
    /// Full text of `INTENT.md`.
    pub intent: String,
    /// Latest cycle number, `null` when no cycles exist.
    pub latest_cycle: Option<u32>,
    /// Full text of `HANDOFF.md` for the latest cycle (empty when absent).
    pub handoff: String,
    /// Full text of `WORKLOG.md` for the latest cycle (empty when absent).
    pub worklog: String,
    /// Count of currently open questions.
    pub open_questions: usize,
    /// All questions parsed from `QUESTIONS.md`.
    pub questions: Vec<ShowQuestion>,
    /// Recent commits on `topic/<slug>` (up to [`RECENT_COMMITS_LIMIT`]).
    pub recent_commits: Vec<ShowCommit>,
    /// INBOX entries with stable ids.
    pub inbox: Vec<InboxEntryView>,
}

impl ShowView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        // Parse the state string back to typed TopicState for the accent.
        // `TopicState` derives `Deserialize` with kebab-case, so we
        // round-trip through `serde_json` for a clean parse.
        let state_typed = serde_json::from_value::<TopicState>(
            serde_json::Value::String(self.frontmatter.state.clone()),
        )
        .unwrap_or(TopicState::Active);

        // Derive blocked-ness at render time from open hard questions —
        // `Blocked` is no longer a persisted state (nothing writes it),
        // so the "blocked" cue must be recomputed here rather than read
        // off `state_typed` directly, mirroring the
        // `selection::topic_eligibility` predicate: only an `Active` /
        // `PiReviewed` topic can be overlaid as blocked; every other
        // state (including a stale on-disk `Blocked` from before this
        // migration) passes through unchanged.
        let open_hard_count = self
            .questions
            .iter()
            .filter(|q| q.is_open && q.priority == "hard")
            .count();
        let derived_state = if matches!(state_typed, TopicState::Active | TopicState::PiReviewed)
            && open_hard_count > 0
        {
            TopicState::Blocked
        } else {
            state_typed
        };

        let mut doc = Document::new(Some(self.topic.clone()));
        doc.with_accent(Field::State(derived_state));

        // Section: Status (KeyValues)
        let fm = &self.frontmatter;
        let priority_typed = match fm.priority.as_str() {
            "high" => Priority::High,
            "low" => Priority::Low,
            _ => Priority::Normal,
        };
        let cadence_label = match fm.review_cadence.as_str() {
            "on-milestones" => ReviewCadence::OnMilestones,
            _ => ReviewCadence::PerCycle,
        };
        let cadence_str = match cadence_label {
            ReviewCadence::PerCycle => "per-cycle",
            ReviewCadence::OnMilestones => "on-milestones",
        };
        let mut status_kv: Vec<(String, Field)> = vec![
            ("state".to_owned(), Field::State(state_typed)),
            ("derived_state".to_owned(), Field::State(derived_state)),
            ("priority".to_owned(), Field::Priority(priority_typed)),
            ("review_cadence".to_owned(), Field::Plain(cadence_str.to_owned())),
            (
                "stall_threshold".to_owned(),
                // CAST: `stall_threshold` is `u32`; `Field::Count` takes `u64`.
                // A stall threshold is a small positive integer (design
                // mandates >= 1); widening to u64 is safe and value-preserving.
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

        doc.push(Block::Section {
            title: "Status".to_owned(),
            blocks: vec![Block::KeyValues(std::mem::take(&mut status_kv))],
            accent: None,
        });

        // Section: Intent
        doc.push(Block::Section {
            title: "Intent".to_owned(),
            blocks: vec![if self.intent.trim().is_empty() {
                Block::Empty("(none)".to_owned())
            } else {
                Block::Markdown(self.intent.clone())
            }],
            accent: None,
        });

        // Section: Latest cycle
        let cycle_label = self
            .latest_cycle
            .map_or_else(|| "(none)".to_owned(), |n| format!("cycle-{n:03}"));
        let mut cycle_blocks: Vec<Block> = Vec::new();
        if !self.handoff.is_empty() {
            cycle_blocks.push(Block::Heading {
                level: 3,
                text: "HANDOFF.md".to_owned(),
            });
            cycle_blocks.push(Block::Markdown(self.handoff.clone()));
        }
        if !self.worklog.is_empty() {
            cycle_blocks.push(Block::Heading {
                level: 3,
                text: "WORKLOG.md".to_owned(),
            });
            cycle_blocks.push(Block::Markdown(self.worklog.clone()));
        }
        if cycle_blocks.is_empty() {
            cycle_blocks.push(Block::Empty("(none)".to_owned()));
        }
        doc.push(Block::Section {
            title: format!("Latest cycle: {cycle_label}"),
            blocks: cycle_blocks,
            accent: None,
        });

        // Section: Open questions
        let open_items: Vec<String> = self
            .questions
            .iter()
            .filter(|q| q.is_open)
            .map(|q| {
                // Soft open questions get a `[soft]` tag so the PI sees
                // which questions gate the cycle (hard, unmarked) versus
                // steering-only (soft).
                let tag = if q.priority == "soft" { " [soft]" } else { "" };
                format!("{}  {}{tag}", q.id, q.prompt)
            })
            .collect();
        let open_section_title = format!("Open questions ({})", self.open_questions);
        doc.push(Block::Section {
            title: open_section_title,
            blocks: vec![if open_items.is_empty() {
                Block::Empty("(none)".to_owned())
            } else {
                Block::List {
                    ordered: false,
                    items: open_items,
                }
            }],
            accent: None,
        });

        // Section: Inbox
        // Each entry tagged with its short SHA-256 id so the agent can
        // grep this output for `[ID <hex>` and pass the matching full id
        // back to `umbod inbox-ack --items <id>`. Full 64-char ids live
        // in the JSON view; human/llm paths print the 7-char prefix.
        //
        // EXPLICIT: the trailing marker after the short id is ASCII
        // `"..."`, never the retired Unicode `…` (canon
        // `__canons__/wkas-output-ux/00-tokens_v0.md` lines 82-84: the
        // Unicode ellipsis is forbidden as a truncation indicator, and
        // `[ID <hex>...]` is exactly that — signalling the 7-char
        // prefix is not the full id). v0.8.1 patch: this was the last
        // Unicode-glyph emission site in `src/`.
        let inbox_items: Vec<String> = self
            .inbox
            .iter()
            .map(|e| {
                let short = short_entry_id(&e.id);
                let key = e.key.as_deref().map_or_else(String::new, |k| format!("{k} "));
                format!("{key}[ID {short}...]  {preview}", preview = e.preview)
            })
            .collect();
        let inbox_section_title = format!("Inbox ({})", self.inbox.len());
        let mut inbox_blocks: Vec<Block> = Vec::new();
        if inbox_items.is_empty() {
            inbox_blocks.push(Block::Empty("(none)".to_owned()));
        } else {
            inbox_blocks.push(Block::List {
                ordered: false,
                items: inbox_items,
            });
            inbox_blocks.push(Block::Paragraph(
                "(pass the full id from `umbod show --json` \
                 to `umbod inbox-ack --items <id>`)"
                    .to_owned(),
            ));
        }
        doc.push(Block::Section {
            title: inbox_section_title,
            blocks: inbox_blocks,
            accent: None,
        });

        // Section: Recent commits
        let commit_items: Vec<String> = self
            .recent_commits
            .iter()
            .map(|c| {
                // INDEX: OIDs are 40-char ASCII hex; the 7-char prefix is the
                // canonical short form mirroring `git log --oneline`.
                let short = c.oid.get(..7).unwrap_or(&c.oid);
                format!("{short}  {}", c.summary)
            })
            .collect();
        doc.push(Block::Section {
            title: "Recent commits".to_owned(),
            blocks: vec![if commit_items.is_empty() {
                Block::Empty("(none — branch missing or no commits)".to_owned())
            } else {
                Block::List {
                    ordered: false,
                    items: commit_items,
                }
            }],
            accent: None,
        });

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run `umbod show <topic>` against `project_root`, writing to stdout.
///
/// Looks up `topic_slug` via [`load_topic`] and aggregates the
/// per-topic artifacts. The resolved `mode` and `color` are threaded
/// through from the CLI shim so all three output modes are supported.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` is missing, or `topic_slug`'s own `STATUS.md` is
///   malformed (a sibling's is never read);
/// - `topic_slug` does not match any topic on disk;
/// - QUESTIONS.md fails to parse strictly.
pub fn run_show(
    project_root: &Path,
    topic_slug: &str,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_show_to(project_root, topic_slug, mode, color, &mut std::io::stdout().lock())
}

/// Writer-aware implementation of `umbod show <topic>`.
///
/// Accepts an explicit [`OutputMode`] and [`ColorConfig`] plus any
/// [`std::io::Write`] sink. This is the single public writer entry
/// point used by integration tests (all three output modes) and by
/// [`run_show`] (stdout path).
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `__threads__/` is missing, or `topic_slug`'s own `STATUS.md` is
///   malformed (a sibling's is never read);
/// - `topic_slug` does not match any topic on disk;
/// - QUESTIONS.md fails to parse strictly;
/// - writing to `out` fails.
pub fn run_show_to<W: std::io::Write>(
    project_root: &Path,
    topic_slug: &str,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let view = build_show_view(project_root, topic_slug)?;

    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view)
                    .unwrap_or_else(|_| "{}".to_owned()),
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

/// Gather all per-topic data into a [`ShowView`].
///
/// # Errors
///
/// See [`run_show`].
fn build_show_view(project_root: &Path, topic_slug: &str) -> Result<ShowView> {
    // EXPLICIT: `.map_err(UmbodError::from)` — a bare `?` here would
    // resolve anyhow's blanket `From<E> for anyhow::Error` and silently
    // preserve the untyped E_INTERNAL/15 fallback.
    let loaded = load_topic(project_root, topic_slug).map_err(UmbodError::from)?;
    let topic = &loaded;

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
        .map_err(|e| crate::commands::shared::map_questions_error(&topic.slug, e))?;
    let open_q = count_open(topic).unwrap_or(0);

    let recent_commits = recent_commits_for(project_root, topic).unwrap_or_default();

    let fm = &topic.status;
    let priority_str = match fm.priority {
        crate::state::Priority::High => "high",
        crate::state::Priority::Normal => "normal",
        crate::state::Priority::Low => "low",
    };
    let cadence_str = match fm.review_cadence {
        crate::state::ReviewCadence::PerCycle => "per-cycle",
        crate::state::ReviewCadence::OnMilestones => "on-milestones",
    };

    let frontmatter = ShowFrontmatter {
        topic: fm.topic.clone(),
        state: format!("{}", fm.state),
        priority: priority_str.to_owned(),
        review_cadence: cadence_str.to_owned(),
        stall_threshold: fm.stall_threshold,
        escalation_reason: fm.escalation_reason.clone(),
        proposed_resolution: fm.proposed_resolution,
    };

    let questions_view: Vec<ShowQuestion> = questions.iter().map(question_to_view).collect();
    let commits_view: Vec<ShowCommit> = recent_commits
        .iter()
        .map(|c| ShowCommit {
            oid: c.oid.to_string(),
            summary: c.summary.clone(),
        })
        .collect();

    Ok(ShowView {
        topic: topic.slug.clone(),
        frontmatter,
        intent: intent_body,
        latest_cycle: last_cycle_n,
        handoff: handoff_text,
        worklog: worklog_text,
        open_questions: open_q,
        questions: questions_view,
        recent_commits: commits_view,
        inbox: inbox_entries,
    })
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// One commit on the topic branch, captured for the view builder.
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
        .map_err(|e| {
            anyhow!(
                "could not discover git repo at `{}`: {e}",
                project_root.display()
            )
        })?;
    let branch_ref = format!("refs/heads/topic/{}", topic.slug);
    let reference = match repo.find_reference(&branch_ref) {
        Ok(r) => r,
        // EXPLICIT: no topic branch yet — surface as empty list rather
        // than error so `umbod show` works on freshly-init'd topics in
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

/// Convert a parsed [`Question`] into the serialisable [`ShowQuestion`] row.
///
/// Replaces the previous `question_json` helper that returned a raw
/// `serde_json::Value`; the typed view lets serde drive serialisation
/// deterministically instead of constructing the JSON manually.
fn question_to_view(q: &Question) -> ShowQuestion {
    ShowQuestion {
        id: q.id.clone(),
        prompt: q.prompt.clone(),
        asked_cycle: q.asked_cycle,
        priority: q.priority.label().to_owned(),
        answer: q.answer.clone(),
        is_open: q.is_open(),
        status: q.status().label().to_owned(),
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TopicState;
    use crate::ux::render::doc::{Block, Field};

    /// Build a minimal [`ShowView`] for document-shape tests.
    fn minimal_view() -> ShowView {
        ShowView {
            topic: "test-topic".to_owned(),
            frontmatter: ShowFrontmatter {
                topic: "test-topic".to_owned(),
                state: "active".to_owned(),
                priority: "normal".to_owned(),
                review_cadence: "per-cycle".to_owned(),
                stall_threshold: 3,
                escalation_reason: None,
                proposed_resolution: false,
            },
            intent: "some intent\n".to_owned(),
            latest_cycle: Some(1),
            handoff: "handoff text\n".to_owned(),
            worklog: "worklog text\n".to_owned(),
            open_questions: 1,
            // NOTE: `soft` by default so this base fixture is NOT derived
            // as blocked (see `to_document_has_state_accent`); tests that
            // care about the derived-blocked overlay build their own
            // hard-priority question (see
            // `to_document_hard_open_question_derives_blocked_accent`).
            questions: vec![ShowQuestion {
                id: "Q-001".to_owned(),
                prompt: "Is the sky blue?".to_owned(),
                asked_cycle: Some(1),
                priority: "soft".to_owned(),
                answer: None,
                is_open: true,
                status: "open".to_owned(),
            }],
            recent_commits: vec![ShowCommit {
                // INDEX: a 40-char hex string simulating a git SHA-1 OID.
                oid: "abcdef1234567890".repeat(3)[..40].to_owned(),
                summary: "test commit".to_owned(),
            }],
            inbox: Vec::new(),
        }
    }

    #[test]
    fn to_document_has_state_accent() {
        let view = minimal_view();
        let doc = view.to_document();
        assert_eq!(
            doc.accent,
            Some(Field::State(TopicState::Active)),
            "document accent must be Field::State(Active) for active topic",
        );
    }

    #[test]
    fn to_document_hard_open_question_derives_blocked_accent() {
        // `Blocked` is no longer persisted (nothing writes it now); an
        // `active` topic with an open *hard* question must still render
        // as blocked, derived at render time from the question list.
        let mut view = minimal_view();
        view.questions[0].priority = "hard".to_owned();
        let doc = view.to_document();
        assert_eq!(
            doc.accent,
            Some(Field::State(TopicState::Blocked)),
            "active topic with an open hard question must derive a Blocked accent",
        );

        let status_section = doc.blocks.iter().find(|b| {
            matches!(b, Block::Section { title, .. } if title == "Status")
        });
        let Some(Block::Section { blocks, .. }) = status_section else {
            panic!("Status section must exist");
        };
        let Some(Block::KeyValues(pairs)) =
            blocks.iter().find(|b| matches!(b, Block::KeyValues(_)))
        else {
            panic!("Status KeyValues block must exist");
        };
        let derived = pairs.iter().find(|(k, _)| k == "derived_state");
        assert_eq!(
            derived.map(|(_, v)| v.clone()),
            Some(Field::State(TopicState::Blocked)),
            "Status KeyValues must carry a derived_state=blocked row; got: {pairs:?}",
        );
        // The raw persisted `state` row is left untouched (still active) —
        // only the derived overlay reflects the open hard question.
        let raw_state = pairs.iter().find(|(k, _)| k == "state");
        assert_eq!(
            raw_state.map(|(_, v)| v.clone()),
            Some(Field::State(TopicState::Active)),
            "the persisted `state` row must remain untouched; got: {pairs:?}",
        );
    }

    #[test]
    fn to_document_soft_open_question_does_not_derive_blocked() {
        // The base fixture carries a `soft` open question — soft
        // questions must never gate the derived-blocked overlay.
        let view = minimal_view();
        let doc = view.to_document();
        assert_eq!(
            doc.accent,
            Some(Field::State(TopicState::Active)),
            "a soft open question must not derive a Blocked accent",
        );
    }

    #[test]
    fn to_document_title_is_topic_slug() {
        let view = minimal_view();
        let doc = view.to_document();
        assert_eq!(doc.title.as_deref(), Some("test-topic"));
    }

    #[test]
    fn to_document_has_six_sections() {
        let view = minimal_view();
        let doc = view.to_document();
        let section_count = doc.blocks.iter().filter(|b| matches!(b, Block::Section { .. })).count();
        assert_eq!(section_count, 6, "expected Status/Intent/Latest cycle/Open questions/Inbox/Recent commits");
    }

    #[test]
    fn to_document_open_question_in_list() {
        let view = minimal_view();
        let doc = view.to_document();
        // Find the Open questions section
        let open_q_section = doc.blocks.iter().find(|b| {
            matches!(b, Block::Section { title, .. } if title.starts_with("Open questions"))
        });
        assert!(open_q_section.is_some(), "Open questions section must exist");
        if let Some(Block::Section { blocks, .. }) = open_q_section {
            let has_list = blocks.iter().any(|b| matches!(b, Block::List { .. }));
            assert!(has_list, "open questions section must contain a List block");
        }
    }

    #[test]
    fn to_document_soft_question_gets_tag() {
        let mut view = minimal_view();
        view.questions[0].priority = "soft".to_owned();
        let doc = view.to_document();
        if let Some(Block::Section { blocks, .. }) = doc.blocks.iter().find(|b| {
            matches!(b, Block::Section { title, .. } if title.starts_with("Open questions"))
        }) {
            if let Some(Block::List { items, .. }) = blocks.first() {
                assert!(
                    items[0].contains("[soft]"),
                    "soft open question must have [soft] tag; got: {:?}",
                    items[0],
                );
            }
        }
    }

    #[test]
    fn to_document_inbox_empty_renders_empty_block() {
        let view = minimal_view(); // inbox is empty
        let doc = view.to_document();
        if let Some(Block::Section { blocks, .. }) = doc.blocks.iter().find(|b| {
            matches!(b, Block::Section { title, .. } if title.starts_with("Inbox"))
        }) {
            let has_empty = blocks.iter().any(|b| matches!(b, Block::Empty(_)));
            assert!(has_empty, "empty inbox must produce an Empty block");
        }
    }
}
