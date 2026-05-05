//! `wkas search-reports <query> [--topic X] [--type Y]` — grep
//! `__reports__/` and surface filename + matching lines.
//!
//! Filename convention (per the writing-reports skill referenced by
//! the design plan): `<round>-<name>_v<version>.md` under
//! `__reports__/<topic>/`. The `--type` filter does **prefix match**
//! on the `<name>` segment (i.e. ignoring the `<round>-` prefix and
//! the `_v<version>.md` suffix).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde_json::json;
use walkdir::WalkDir;

use crate::cli::ReportType;

/// One file's matches.
#[derive(Debug, Clone)]
struct FileHit {
    path: PathBuf,
    topic: String,
    name_segment: String,
    matches: Vec<MatchLine>,
}

/// One line that matched the query.
#[derive(Debug, Clone)]
struct MatchLine {
    /// 1-based line number.
    line: u32,
    /// Verbatim line text (trim_end).
    text: String,
}

/// Run `wkas search-reports`, writing to stdout.
///
/// `topic_filter` restricts the walk to one topic subdir under
/// `__reports__/`. `type_filter` does prefix-match on the `<name>`
/// segment of `<round>-<name>_v<version>.md`.
///
/// # Errors
///
/// Returns [`anyhow::Error`] for any filesystem walk failure that
/// is not "directory missing" (an absent `__reports__/` returns the
/// empty result without erroring).
pub fn run_search_reports(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    json_mode: bool,
) -> Result<()> {
    let mut stdout = std::io::stdout();
    run_search_reports_to(
        project_root,
        query,
        topic_filter,
        type_filter,
        json_mode,
        &mut stdout,
    )
}

/// Same as [`run_search_reports`] but writes into the supplied writer.
///
/// # Errors
///
/// See [`run_search_reports`]. Additionally returns I/O errors from `out`.
pub fn run_search_reports_to<W: std::io::Write>(
    project_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
    json_mode: bool,
    out: &mut W,
) -> Result<()> {
    let reports_root = project_root.join("__reports__");
    let hits = if reports_root.is_dir() {
        walk_reports(&reports_root, query, topic_filter, type_filter)?
    } else {
        Vec::new()
    };

    if json_mode {
        let payload: Vec<serde_json::Value> = hits
            .iter()
            .map(|h| {
                json!({
                    "path": h.path.display().to_string(),
                    "topic": h.topic,
                    "name_segment": h.name_segment,
                    "matches": h.matches
                        .iter()
                        .map(|m| json!({
                            "line": m.line,
                            "text": m.text,
                        }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect();
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "[]".to_owned()),
        )?;
    } else {
        if hits.is_empty() {
            writeln!(out, "no matches for query `{query}`")?;
        }
        for h in &hits {
            writeln!(
                out,
                "{path}  [topic={topic}, name={name}]",
                path = h.path.display(),
                topic = h.topic,
                name = h.name_segment,
            )?;
            for m in &h.matches {
                writeln!(out, "  {line}: {text}", line = m.line, text = m.text)?;
            }
        }
    }
    Ok(())
}

/// Walk `<reports_root>/<topic>/<round>-<name>_v<version>.md` and
/// collect [`FileHit`] entries that match `query`.
fn walk_reports(
    reports_root: &Path,
    query: &str,
    topic_filter: Option<&str>,
    type_filter: Option<ReportType>,
) -> Result<Vec<FileHit>> {
    let mut hits: Vec<FileHit> = Vec::new();
    let type_prefix = type_filter.map(report_type_prefix);

    for entry in WalkDir::new(reports_root).follow_links(false).into_iter() {
        let entry = entry.with_context(|| format!("walking `{}`", reports_root.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        // BORROW: file_name returns Option<&OsStr>; only used for the
        // prefix tests against the report-filename grammar.
        let Some(file_name) = path.file_name().and_then(|os| os.to_str()) else {
            continue;
        };
        if !file_name.ends_with(".md") {
            continue;
        }
        // Determine the topic dir name (the path component just below
        // reports_root). Skip files that aren't exactly two levels deep.
        let rel = match path.strip_prefix(reports_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let comps: Vec<_> = rel.components().collect();
        if comps.len() != 2 {
            continue;
        }
        // INDEX: `comps` was just bounds-checked to have exactly 2
        // elements via the equality test above.
        let topic = comps[0].as_os_str().to_string_lossy().into_owned();
        if let Some(tf) = topic_filter {
            if topic != tf {
                continue;
            }
        }

        let Some((_round, rest)) = file_name.split_once('-') else {
            continue;
        };
        // Strip the `_v<digits>.md` suffix. Look for the *last* `_v`
        // followed by digits and `.md`.
        let name_segment = strip_version_suffix(rest).unwrap_or_else(|| rest.to_owned());
        if let Some(prefix) = type_prefix {
            if !name_segment.starts_with(prefix) {
                continue;
            }
        }

        // Read and grep the file.
        let body = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let mut matches: Vec<MatchLine> = Vec::new();
        for (idx, line) in body.lines().enumerate() {
            if line.contains(query) {
                // CAST: line numbers are 1-based and bounded by the
                // file's line count, which is well within u32 for any
                // editor-friendly file.
                #[allow(clippy::cast_possible_truncation)]
                let line_no = (idx + 1) as u32;
                matches.push(MatchLine {
                    line: line_no,
                    text: line.trim_end().to_owned(),
                });
            }
        }
        if matches.is_empty() {
            continue;
        }
        hits.push(FileHit {
            path: path.to_path_buf(),
            topic,
            name_segment,
            matches,
        });
    }
    Ok(hits)
}

/// Map a [`ReportType`] enum into the canonical `<name>` prefix used
/// in `__reports__/<topic>/<round>-<name>_v<version>.md`.
fn report_type_prefix(t: ReportType) -> &'static str {
    match t {
        ReportType::Analysis => "analysis",
        ReportType::Issue => "issue",
        ReportType::Test => "test",
        ReportType::Knowledge => "knowledge",
    }
}

/// Strip the `_v<digits>.md` suffix from a filename remainder.
///
/// Returns the leading `<name>` slice (or `None` when the suffix shape
/// did not match — caller falls back to the unstripped form so we
/// never silently swallow non-conforming files).
fn strip_version_suffix(rest: &str) -> Option<String> {
    let stripped = rest.strip_suffix(".md")?;
    let v_idx = stripped.rfind("_v")?;
    // INDEX: `v_idx` is an index into `stripped` produced by `rfind`;
    // splitting at v_idx is bounds-safe and on a UTF-8 boundary
    // because `_v` is pure ASCII.
    let (name, version) = stripped.split_at(v_idx);
    let after_v = version.strip_prefix("_v")?;
    if after_v.chars().all(|c| c.is_ascii_digit()) && !after_v.is_empty() {
        Some(name.to_owned())
    } else {
        None
    }
}
