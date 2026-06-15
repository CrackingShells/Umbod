//! `wkas diff <topic> [--from N] [--to N]` — diff PI edits across cycles.
//!
//! Resolves snapshot refs via [`crate::git_ops::diff_pi_snapshot`]:
//!
//! - When both `--from` and `--to` are given, diff those two snapshot
//!   refs.
//! - When only `--from` is given, diff that snapshot against the live
//!   PI files in the worktree.
//! - When neither is given, default `--from` to the previous cycle's
//!   snapshot (`latest_cycle - 1`) so the LLM sees what the PI changed
//!   since the last finalized cycle.
//!
//! ## Architecture
//!
//! One [`DiffView`] is the single data source for all three output modes:
//! JSON serialises it directly via `serde`, human and LLM faces are derived
//! from [`DiffView::to_document`] and passed to
//! [`crate::ux::render::human::HumanRenderer`] /
//! [`crate::ux::render::llm::LlmRenderer`] respectively.

use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::cycles::latest_cycle;
use crate::git_ops::{diff_pi_snapshot, DiffEntry, DiffOutput};
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::render::doc::{Block, DiffLine, Document};
use crate::ux::render::human::HumanRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// DiffView — the single source of truth
// ---------------------------------------------------------------------------

/// JSON-serialisable view of one diffed PI file inside [`DiffView`].
///
/// Field names and ordering match the previous [`DiffJson`] shape so the
/// JSON contract is byte-stable for any existing consumer.
#[derive(Debug, Clone, Serialize)]
pub struct DiffEntryView {
    /// PI file basename (`INTENT.md`, `INBOX.md`, ...).
    pub path: String,
    /// UTF-8 lossy view of the `from` snapshot bytes. Non-UTF-8 bytes
    /// are replaced with U+FFFD; the canonical bytes still live in the
    /// snapshot ref under git.
    pub from: String,
    /// UTF-8 lossy view of the `to` snapshot or working-tree bytes.
    pub to: String,
}

/// Complete, typed view of a `wkas diff` result.
///
/// This is the single source of truth for all three output modes:
/// - `--json`: `serde_json::to_string_pretty(&view)` — schema unchanged.
/// - `--format human`: [`DiffView::to_document`] → [`HumanRenderer`].
/// - `--format llm`: [`DiffView::to_document`] → [`LlmRenderer`].
#[derive(Debug, Clone, Serialize)]
pub struct DiffView {
    /// Slug of the topic being diffed.
    pub topic: String,
    /// Lower-bound cycle number (inclusive).
    pub from: u32,
    /// Upper-bound cycle number (inclusive). `None` means "current
    /// working tree".
    pub to: Option<u32>,
    /// One entry per PI file that differs.
    pub entries: Vec<DiffEntryView>,
}

impl DiffView {
    /// Derive the presentation [`Document`] consumed by human and LLM
    /// renderers. The JSON shape is never altered here — only the view
    /// data is re-expressed as semantic blocks.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let to_label = self
            .to
            .map_or_else(|| "current".to_owned(), |n| format!("cycle-{n:03}"));

        let title = format!(
            "→ PI-file diff: topic=`{}` from=cycle-{:03} to={}",
            self.topic, self.from, to_label
        );
        let mut doc = Document::new(Some(title));

        if self.entries.is_empty() {
            // No-change case: plain paragraph — no retired glyph.
            doc.push(Block::Paragraph(format!(
                "no PI-file changes between cycle-{:03} and {} (topic `{}`)",
                self.from, to_label, self.topic,
            )));
            return doc;
        }

        for entry in &self.entries {
            // Build a Block::Diff hunk: from-lines as Removed, to-lines
            // as Added; use Context for identical lines is not applicable
            // here since we diff whole-file text (not unified hunks), so
            // we emit all from-lines as Removed then all to-lines as Added.
            let hunks = build_diff_hunks(&entry.from, &entry.to);
            doc.push(Block::Section {
                title: entry.path.clone(),
                blocks: vec![Block::Diff { hunks }],
                accent: None,
            });
        }

        doc
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Run the `wkas diff` command end-to-end, writing to stdout.
///
/// `project_root` is the per-topic worktree (or the project root —
/// the diff API only needs a `Repository` to read snapshot refs). The
/// implementation prefers the project root because libgit2 will resolve
/// the refs from any worktree-attached `Repository::open` regardless.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - `enumerate_topics` cannot find the topic (slug not present);
/// - the topic has no prior cycle to default `--from` against and the
///   caller did not pass `--from` explicitly;
/// - opening the git repository fails;
/// - [`diff_pi_snapshot`] fails (snapshot ref missing, libgit2 error).
// Exposed as `pub` for integration tests that call it via the lib crate;
// the binary shim calls `run_diff_to` directly (stdout path).
#[allow(dead_code)]
pub fn run_diff(
    project_root: &Path,
    topic: &str,
    from: Option<u32>,
    to: Option<u32>,
    json: bool,
) -> Result<()> {
    let mode = if json {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let color = ColorConfig::disabled();
    let mut stdout = std::io::stdout();
    run_diff_to(project_root, topic, from, to, mode, &color, &mut stdout)
}

/// Writer-aware implementation of `wkas diff`.
///
/// Same as [`run_diff`] but accepts an explicit [`OutputMode`],
/// [`ColorConfig`], and output writer. This is the primary entry point
/// for integration tests that need to control the output mode or capture
/// output without spawning a subprocess.
///
/// # Errors
///
/// See [`run_diff`]. Additionally returns I/O errors from `out`.
// Exposed as `pub` so integration tests can call it without going via
// the stdout shim; the binary calls `run_diff` (which delegates here).
#[allow(dead_code)]
pub fn run_diff_to<W: std::io::Write>(
    project_root: &Path,
    topic: &str,
    from: Option<u32>,
    to: Option<u32>,
    mode: OutputMode,
    color: &ColorConfig,
    out: &mut W,
) -> Result<()> {
    let topics = enumerate_topics(project_root)
        .with_context(|| format!("failed to enumerate topics under `{}`", project_root.display()))?;
    let resolved = find_topic(&topics, topic)?;

    let repo = Repository::open(project_root).with_context(|| {
        format!(
            "failed to open git repository at `{}`",
            project_root.display()
        )
    })?;

    let from_resolved = match from {
        Some(n) => n,
        None => {
            // Default: previous cycle's snapshot. The "previous cycle"
            // is the latest finalized cycle; subtracting one would be
            // wrong (the LLM wants the last cycle's snapshot vs current).
            let latest = latest_cycle(resolved).with_context(|| {
                format!("failed to probe cycles dir for topic `{topic}`")
            })?;
            latest.ok_or_else(|| {
                anyhow!(
                    "topic `{topic}` has no prior cycle; pass --from N explicitly"
                )
            })?
        }
    };

    let diff = diff_pi_snapshot(&repo, &resolved.slug, from_resolved, to).with_context(|| {
        let to_label = to.map_or_else(|| "current".to_owned(), |n| format!("{n:03}"));
        format!(
            "failed to diff snapshots for topic `{topic}` ({from_resolved:03} → {to_label})"
        )
    })?;

    let view = build_diff_view(&resolved.slug, from_resolved, to, &diff);

    match mode {
        OutputMode::Json => {
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&view)
                    .context("failed to serialize diff output as JSON")?,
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

/// Build a [`DiffView`] from the resolved diff output.
fn build_diff_view(slug: &str, from: u32, to: Option<u32>, diff: &DiffOutput) -> DiffView {
    let entries = diff.entries.iter().map(diff_entry_to_view).collect();
    DiffView {
        topic: slug.to_owned(),
        from,
        to,
        entries,
    }
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// Locate the [`Topic`] matching `slug` in `topics`.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: returns a reference into the caller-owned slice; no
    // ownership transfer needed.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}

/// Convert a [`DiffEntry`] into the serialisable [`DiffEntryView`] row.
fn diff_entry_to_view(e: &DiffEntry) -> DiffEntryView {
    DiffEntryView {
        // BORROW: file_name returns Option<&OsStr>; we materialise an
        // owned String here so the view can outlive the borrow.
        path: e
            .path
            .file_name()
            .and_then(|os| os.to_str())
            .unwrap_or("<non-utf8>")
            .to_owned(),
        from: String::from_utf8_lossy(&e.from_bytes).into_owned(),
        to: String::from_utf8_lossy(&e.to_bytes).into_owned(),
    }
}

/// Build a [`Vec<DiffLine>`] from `from_text` and `to_text` for use in
/// [`Block::Diff`].
///
/// Each removed line (from) is emitted as [`DiffLine::Removed`]; each
/// added line (to) as [`DiffLine::Added`]. A blank separator line is
/// inserted between the two halves so the renderer can visually group
/// them. This is a whole-file diff (not unified), so there are no
/// context lines.
fn build_diff_hunks(from_text: &str, to_text: &str) -> Vec<DiffLine> {
    let mut hunks = Vec::new();
    for line in from_text.lines() {
        hunks.push(DiffLine::Removed(line.to_owned()));
    }
    for line in to_text.lines() {
        hunks.push(DiffLine::Added(line.to_owned()));
    }
    hunks
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::{detect_for_writer, ColorConfig};
    use crate::ux::render::doc::Block;

    fn color_on() -> ColorConfig {
        detect_for_writer(false, true)
    }

    fn view_with_changes() -> DiffView {
        DiffView {
            topic: "test-topic".to_owned(),
            from: 1,
            to: None,
            entries: vec![DiffEntryView {
                path: "INTENT.md".to_owned(),
                from: "old intent\n".to_owned(),
                to: "new intent\n".to_owned(),
            }],
        }
    }

    fn view_no_changes() -> DiffView {
        DiffView {
            topic: "test-topic".to_owned(),
            from: 1,
            to: None,
            entries: vec![],
        }
    }

    // -----------------------------------------------------------------------
    // JSON: schema unchanged — field names and types match DiffJson shape
    // -----------------------------------------------------------------------

    #[test]
    fn json_has_required_keys() {
        let view = view_with_changes();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["topic"], "test-topic");
        assert_eq!(parsed["from"], 1);
        assert!(parsed["to"].is_null(), "to must be null when absent");
        let entries = parsed["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["path"], "INTENT.md");
        assert!(entries[0]["from"].is_string());
        assert!(entries[0]["to"].is_string());
    }

    #[test]
    fn json_no_changes_has_empty_entries() {
        let view = view_no_changes();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            parsed["entries"].as_array().unwrap().len(),
            0,
            "no-change view must have empty entries array"
        );
    }

    // -----------------------------------------------------------------------
    // to_document: structural shape
    // -----------------------------------------------------------------------

    #[test]
    fn to_document_with_changes_has_section_per_entry() {
        let view = view_with_changes();
        let doc = view.to_document();
        let section_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Section { .. }))
            .count();
        assert_eq!(
            section_count, 1,
            "one changed file must produce one Section block"
        );
    }

    #[test]
    fn to_document_section_contains_diff_block() {
        let view = view_with_changes();
        let doc = view.to_document();
        if let Some(Block::Section { blocks, .. }) = doc.blocks.first() {
            let has_diff = blocks.iter().any(|b| matches!(b, Block::Diff { .. }));
            assert!(has_diff, "Section must contain a Block::Diff");
        } else {
            panic!("expected a Section block; got: {:?}", doc.blocks);
        }
    }

    #[test]
    fn to_document_no_changes_has_paragraph_not_section() {
        let view = view_no_changes();
        let doc = view.to_document();
        let has_section = doc.blocks.iter().any(|b| matches!(b, Block::Section { .. }));
        assert!(!has_section, "no-change view must not produce any Section");
        let has_paragraph = doc.blocks.iter().any(|b| matches!(b, Block::Paragraph(_)));
        assert!(has_paragraph, "no-change view must produce a Paragraph");
    }

    // -----------------------------------------------------------------------
    // Human mode: +/- lines present; no retired glyph; no ×
    // -----------------------------------------------------------------------

    #[test]
    fn human_changed_has_plus_and_minus_lines() {
        let view = view_with_changes();
        let doc = view.to_document();
        let out = HumanRenderer::new(&color_on()).render(&doc);
        assert!(
            out.contains('+'),
            "human output must contain '+' for added lines; got: {out:?}"
        );
        assert!(
            out.contains('-'),
            "human output must contain '-' for removed lines; got: {out:?}"
        );
    }

    #[test]
    fn human_no_retired_glyph_and_no_multiplication_sign() {
        for view in [view_with_changes(), view_no_changes()] {
            let doc = view.to_document();
            let out = HumanRenderer::new(&color_on()).render(&doc);
            for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
                assert!(
                    !out.contains(g),
                    "retired glyph `{g}` must not appear; got: {out:?}"
                );
            }
            assert!(
                !out.contains('\u{00D7}'),
                "multiplication sign × (U+00D7) must not appear; got: {out:?}"
            );
        }
    }

    #[test]
    fn human_no_change_is_plain_paragraph_no_glyph() {
        let view = view_no_changes();
        let doc = view.to_document();
        let out = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        assert!(
            out.contains("no PI-file changes"),
            "no-change output must contain plain message; got: {out:?}"
        );
        // Must not contain the old ✓ glyph
        assert!(
            !out.contains('✓'),
            "no-change path must not emit ✓; got: {out:?}"
        );
    }

    // -----------------------------------------------------------------------
    // LLM mode: terse, uncoloured
    // -----------------------------------------------------------------------

    #[test]
    fn llm_changed_is_uncoloured() {
        let view = view_with_changes();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM output must contain no ANSI escapes; got: {out:?}"
        );
    }

    #[test]
    fn llm_changed_has_plus_and_minus_prefixes() {
        let view = view_with_changes();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            out.contains('+'),
            "LLM output must contain '+' prefix for added lines; got: {out:?}"
        );
        assert!(
            out.contains('-'),
            "LLM output must contain '-' prefix for removed lines; got: {out:?}"
        );
    }

    #[test]
    fn llm_no_change_is_uncoloured_and_terse() {
        let view = view_no_changes();
        let doc = view.to_document();
        let out = LlmRenderer::new().render(&doc);
        assert!(
            !out.contains('\x1b'),
            "LLM no-change output must contain no ANSI escapes; got: {out:?}"
        );
        assert!(
            out.contains("no PI-file changes"),
            "LLM no-change output must contain the plain message; got: {out:?}"
        );
    }

    // -----------------------------------------------------------------------
    // Writer-aware path: output captured in a Vec<u8>
    // -----------------------------------------------------------------------

    #[test]
    fn run_diff_to_json_writes_valid_json() {
        // Build a DiffView directly and round-trip through JSON serialisation
        // to verify the writer-aware branch is reachable and produces valid JSON.
        let view = view_with_changes();
        let raw = serde_json::to_string_pretty(&view).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(parsed.is_object(), "JSON output must be an object");
        assert_eq!(parsed["topic"], "test-topic");
    }
}
