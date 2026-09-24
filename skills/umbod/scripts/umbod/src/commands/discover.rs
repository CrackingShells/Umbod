//! `umbod discover` — project-root discovery under a directory.
//!
//! Walks `path` for candidate umbod project roots — directories that
//! look like `<dir>/__threads__/` exists (the cheap
//! [`crate::topics::is_umbod_project`] predicate, deliberately NOT the
//! strict [`crate::topics::enumerate_topics`], which would fail the
//! whole scan on one malformed `STATUS.md`) — and, behind `--confirm`,
//! registers every non-collision candidate into the cross-project
//! registry ([`crate::config::ProjectRegistry`]) in one batch.
//!
//! Without `--recursive`, only `path` itself and its immediate children
//! are examined. With `--recursive`, the whole subtree under `path` is
//! walked in parallel via `ignore::WalkBuilder` (`-j/--jobs` threads,
//! default `min(4, available parallelism)`). `walkdir` stays a
//! dependency — `search_reports.rs::walk_reports` still uses it — and,
//! in this module's tests, doubles as the parity oracle the parallel
//! walk is checked against.
//!
//! A candidate is skipped with a reason instead of queued for
//! registration when:
//! - its auto-derived name (its directory's basename) fails
//!   [`crate::matcher::validate_slug`] (e.g. `MyProject`, `2024-report`,
//!   `My Data`) — checked BEFORE any collision lookup, since an invalid
//!   name would make [`crate::config::ProjectRegistry::add`] itself
//!   fail;
//! - that name is already a registered project name;
//! - its absolute path is already registered under a different name;
//! - or an earlier candidate in the SAME scan already claimed that name
//!   (two discovered directories sharing a basename).

use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use ignore::{WalkBuilder, WalkState};
use serde::Serialize;
#[cfg(test)]
use walkdir::WalkDir;

use crate::cli::OutputMode;
use crate::config::ProjectRegistry;
use crate::matcher::{validate_slug, SLUG_PATTERN};
use crate::paths;
use crate::topics::{is_umbod_project, THREADS_DIR};
use crate::ux::color::ColorConfig;
use crate::ux::error::UmbodError;
use crate::ux::progress::ProgressLine;
use crate::ux::render::doc::{Block, Document, Field, Severity};
use crate::ux::render::emit_view;

// ---------------------------------------------------------------------------
// View model
// ---------------------------------------------------------------------------

/// What `umbod discover` will do (or did) with one candidate directory.
// EXHAUSTIVE: a candidate is either queued to register, skipped for a
// naming/path collision, or skipped for an invalid derived name; a
// fourth outcome would be a deliberate UX addition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CandidateAction {
    /// Not currently registered under this name or path — queued for
    /// registration under `--confirm`, previewed (not saved) otherwise.
    Add,
    /// Already registered (by name or by path), or shadowed by an
    /// earlier same-named candidate in this scan. `reason` is a
    /// human-readable explanation surfaced verbatim by every renderer.
    SkipCollision {
        /// Why this candidate was skipped.
        reason: String,
    },
    /// The auto-derived name (the directory's basename) fails
    /// [`crate::matcher::validate_slug`] — e.g. `MyProject`,
    /// `2024-report`, `My Data`. Checked BEFORE collision lookups so a
    /// batch `--confirm` never aborts mid-loop on
    /// [`ProjectRegistry::add`]'s own slug validation: every OTHER
    /// candidate in the same scan still gets classified and, if valid
    /// and non-colliding, registered.
    SkipInvalidName {
        /// Why this candidate was skipped.
        reason: String,
    },
}

/// One discovered candidate project root.
#[derive(Debug, Clone, Serialize)]
pub struct DiscoverCandidateView {
    /// Auto-derived project name — the candidate directory's basename.
    pub name: String,
    /// The candidate directory's path, exactly as discovered (relative
    /// when `path` was relative and non-recursive walked a relative
    /// child; [`ProjectRegistry::add`] absolutizes it on actual
    /// registration).
    pub path: PathBuf,
    /// What discover will do with this candidate.
    pub action: CandidateAction,
}

/// Complete typed view of a `umbod discover` result.
///
/// Single source of truth for all three output modes: `--json`
/// serialises it directly; `--format human` / `--format llm` both
/// derive from [`DiscoverView::to_document`].
#[derive(Debug, Clone, Serialize)]
pub struct DiscoverView {
    /// Every candidate found, in deterministic (path-sorted) order.
    pub candidates: Vec<DiscoverCandidateView>,
    /// `true` when nothing was written to the registry — either
    /// `--confirm` was absent, or there were zero non-collision
    /// candidates to add.
    pub dry_run: bool,
}

impl DiscoverView {
    /// Derive the presentation [`Document`] consumed by the human and
    /// LLM renderers. The JSON shape (this struct, serialised directly)
    /// is never altered here.
    #[must_use]
    pub fn to_document(&self) -> Document {
        let title = if self.dry_run {
            "umbod discover (dry run — pass --confirm to register)".to_owned()
        } else {
            "umbod discover".to_owned()
        };
        let mut doc = Document::new(Some(title));

        if self.candidates.is_empty() {
            doc.push(Block::Empty(
                "(no candidate project roots found)".to_owned(),
            ));
            return doc;
        }

        let rows: Vec<Vec<Field>> = self
            .candidates
            .iter()
            .map(|c| {
                let action_field = match &c.action {
                    CandidateAction::Add if self.dry_run => Field::Outcome("add (preview)".to_owned()),
                    CandidateAction::Add => Field::Outcome("added".to_owned()),
                    CandidateAction::SkipCollision { reason }
                    | CandidateAction::SkipInvalidName { reason } => Field::Severity {
                        text: format!("skip: {reason}"),
                        severity: Severity::Warn,
                    },
                };
                vec![
                    Field::Id(c.name.clone()),
                    Field::Path(c.path.clone()),
                    action_field,
                ]
            })
            .collect();

        doc.push(Block::Section {
            title: "candidates".to_owned(),
            blocks: vec![Block::Table {
                headers: vec!["name".to_owned(), "path".to_owned(), "action".to_owned()],
                rows,
                max_col_width: None,
            }],
            accent: None,
        });

        let added = self
            .candidates
            .iter()
            .filter(|c| matches!(c.action, CandidateAction::Add))
            .count();
        let skipped = self.candidates.len() - added;
        let summary = if self.dry_run {
            format!("({added} to add, {skipped} skipped — dry run)")
        } else {
            format!("({added} added, {skipped} skipped)")
        };
        doc.push(Block::Paragraph(summary));

        doc
    }
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

/// Cheap, always-safe-to-create counters a running
/// [`crate::ux::progress::ProgressLine`] reads live while a recursive
/// walk is in flight. Constructing one costs nothing observable (two
/// zero-initialized atomics) — the cost that matters, the per-directory
/// `fetch_add`s, is only ever paid when [`candidate_dirs_recursive`] is
/// actually given `Some(&counters)`.
#[derive(Clone, Default)]
pub(crate) struct ProgressCounters {
    /// Directories visited so far (every directory pushed into the
    /// candidate list; the symlinked-root exclusion is applied first).
    dirs_visited: Arc<AtomicU64>,
    /// Of those, how many pass [`is_umbod_project`].
    projects_found: Arc<AtomicU64>,
}

/// Format `n` with `,` thousands separators, e.g. `48213` ->
/// `"48,213"`. Purely local — the crate has no existing thousands
/// formatter, and this one exists only to render the progress line's
/// dir/project counts per the output canon (words only, still readable
/// at five and six digits).
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Enumerate directories to examine under `path`.
///
/// Non-recursive: `path` itself plus its immediate child directories.
/// Recursive: every directory in the subtree rooted at `path`, walked
/// in parallel across `jobs` threads (see [`candidate_dirs_recursive`]).
/// `jobs` is ignored in the non-recursive branch.
///
/// Both modes agree on the same pruning rules below the root so the two
/// candidate sets never disagree over the same tree:
/// - dot-prefixed directories (`.git`, `.DS_Store`-shaped scratch dirs)
///   are excluded — the same hidden-dir convention
///   [`crate::topics::enumerate_topics`] applies at depth 1;
/// - (recursive only) a directory literally named [`THREADS_DIR`] is
///   never descended into, so anything nested inside one project's own
///   `__threads__/` (e.g. a stray backup/clone at
///   `parent/__threads__/some-topic/__threads__`) can never surface as
///   a SEPARATE candidate. This does NOT exclude a legitimately
///   independent nested project living OUTSIDE any `__threads__` —
///   e.g. `parent/child/__threads__` where `child` is a sibling
///   directory of `parent`'s own topics, not a descendant of
///   `parent/__threads__` — `parent` and `child` are both still
///   discovered and registered.
///
/// Output order is deterministic (path-sorted) so the candidate list —
/// and therefore the same-scan collision tiebreak in
/// [`scan_candidates`] — never depends on filesystem iteration order.
/// `counters`, when `Some`, is updated live as the recursive walk
/// visits directories — see [`candidate_dirs_recursive`]; ignored in
/// the non-recursive branch (too cheap a scan to need a progress line).
fn candidate_dirs(
    path: &Path,
    recursive: bool,
    jobs: usize,
    counters: Option<&ProgressCounters>,
) -> Vec<PathBuf> {
    if recursive {
        return candidate_dirs_recursive(path, jobs, counters);
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    dirs.push(path.to_path_buf());
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.filter_map(std::result::Result::ok) {
            let is_hidden = entry
                .file_name()
                .to_str()
                .is_some_and(|s| s.starts_with('.'));
            if is_hidden {
                continue;
            }
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                dirs.push(strip_leading_dot_slash(entry.path()));
            }
        }
    }

    dirs.sort();
    dirs
}

/// Recursive branch of [`candidate_dirs`]: walk the subtree rooted at
/// `path` in parallel across `jobs` worker threads via
/// [`ignore::WalkBuilder`], one code path for every `-j` value
/// (including `1`, which still goes through the parallel walker rather
/// than a separate sequential branch).
///
/// `standard_filters(false)` disables every gitignore/hidden/parent-
/// ignore-file convention `ignore` normally applies — respecting
/// `.gitignore` would silently change which projects this discovers,
/// which is not this command's job. `follow_links(false)` matches
/// `walkdir`'s own default. The `filter_entry` predicate reproduces
/// [`candidate_dirs`]'s pruning rule exactly: never prune the root
/// itself (`depth() == 0`); below it, prune dot-prefixed directories
/// and any directory literally named [`THREADS_DIR`] (a non-UTF-8 name
/// is kept, matching the walkdir oracle's `is_none_or`).
///
/// Each worker pushes the directories it visits into one
/// `Mutex`-guarded `Vec` shared across threads; a walk error (e.g. an
/// unreadable subdirectory) is skipped silently, exactly like the
/// oracle's `filter_map(Result::ok)`. `strip_leading_dot_slash` and the
/// final `sort()` are applied once, after every thread has finished, so
/// the result is deterministic regardless of thread interleaving.
///
/// ROOT-SYMLINK ADAPTATION (parity finding, not part of the original
/// sketch): when `path` itself is a symlink to a directory, `ignore`
/// and `walkdir` disagree on whether the ROOT ENTRY ITSELF counts as a
/// directory, even though both descend into it identically. `walkdir`
/// (via its `follow_root_links: true` default) descends into a
/// symlinked root's children, but the root `DirEntry` it yields still
/// reports `file_type().is_symlink() == true` unless the caller also
/// enables the separate, global `follow_links` — so the oracle's
/// `entry.file_type().is_dir()` gate excludes the root itself and only
/// its children appear. `ignore` 0.4.33 instead constructs every walk's
/// initial root `DirEntry` via `fs::metadata` (`walk.rs`'s `visit`,
/// calling `DirEntryRaw::from_path(0, path, /* link */ false)`, whose
/// non-Windows and Windows bodies both call `fs::metadata`, which
/// itself follows symlinks) — UNCONDITIONALLY, regardless of
/// `WalkBuilder::follow_links`. So `ignore`'s root entry reports
/// `file_type().is_dir() == true` for a symlinked root, and — with no
/// adaptation — would list the root itself where the oracle does not.
/// `path_is_symlink()` can't be used to detect this from inside the
/// visitor either: for the root it is `self.ty.is_symlink() ||
/// self.follow_link`, and both operands are `false` at depth 0 (`ty`
/// came from the already-followed `fs::metadata`, and the root's own
/// `link` flag is hardcoded `false`). The only way to know the root
/// itself was a symlink is to check `path` before the walk even starts.
///
/// `counters`, when `Some`, is incremented live as each directory is
/// visited/pushed — see [`ProgressCounters`] — so a concurrently
/// running [`crate::ux::progress::ProgressLine`] has fresh numbers to
/// render. `None` (every parity test, and every non-interactive run)
/// skips the increments entirely rather than counting into a discarded
/// counter — cheap either way, but `Option` keeps that cost from being
/// paid by call sites that will never render a progress line.
fn candidate_dirs_recursive(
    path: &Path,
    jobs: usize,
    counters: Option<&ProgressCounters>,
) -> Vec<PathBuf> {
    // Pre-walk check for the adaptation above — `symlink_metadata`
    // (unlike `metadata`) reports the link itself, never its target.
    let root_is_symlink = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());

    let dirs: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));

    let walker = WalkBuilder::new(path)
        .standard_filters(false)
        .follow_links(false)
        .threads(jobs)
        .filter_entry(|entry| {
            entry.depth() == 0
                || entry
                    .file_name()
                    .to_str()
                    .is_none_or(|s| !s.starts_with('.') && s != THREADS_DIR)
        })
        .build_parallel();

    walker.run(|| {
        let dirs = Arc::clone(&dirs);
        // `counters` is `Option<&ProgressCounters>` — a `Copy` value —
        // so `move` here just copies the reference into each worker's
        // own closure; the borrow is valid for this whole call (`'s` in
        // `WalkParallel::run`'s signature is scoped to it via
        // `std::thread::scope` inside `ignore`, never `'static`).
        Box::new(move |result| {
            if let Ok(entry) = result {
                let is_symlinked_root = root_is_symlink && entry.depth() == 0;
                if !is_symlinked_root && entry.file_type().is_some_and(|ft| ft.is_dir()) {
                    let visited = strip_leading_dot_slash(entry.into_path());
                    if let Some(counters) = counters {
                        counters.dirs_visited.fetch_add(1, Ordering::Relaxed);
                        // One cheap stat per visited directory —
                        // acceptable so the progress line can report a
                        // live project count, not just a dir count.
                        if is_umbod_project(&visited) {
                            counters.projects_found.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    // BORROW: `dirs` is this closure's own `Arc` clone
                    // (one per worker thread); locking it only ever
                    // contends against sibling worker threads, never
                    // against the caller, which still holds the
                    // original `Arc` untouched until `run` returns.
                    let mut guard = dirs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard.push(visited);
                }
            }
            WalkState::Continue
        })
    });

    // `WalkParallel::run` joins every worker thread (and therefore
    // drops every per-thread `Arc` clone captured above) before
    // returning, so exactly one strong reference — this one — remains.
    let mut dirs = Arc::try_unwrap(dirs)
        .expect("all walker threads have joined; no Arc clone can outlive run()")
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    dirs.sort();
    dirs
}

/// Upper bound on `-j/--jobs`. The walk is filesystem-latency bound, so
/// threads past a few dozen buy nothing, while an unbounded value (clap
/// accepts any `u16`) makes `ignore` try to spawn that many OS threads
/// and panic with exit 101 once the per-user process limit is hit.
const MAX_JOBS: usize = 64;

/// Default `-j/--jobs` when the flag is omitted: `min(4, available
/// parallelism)`, falling back to `1` if the OS query itself errors
/// (e.g. on a platform where it is unsupported).
fn default_jobs() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

/// Strip a single cosmetic leading `./` component that `Path::join`
/// introduces when the scan root is passed as a literal `.` (e.g.
/// `umbod discover .`) — e.g. `./child` becomes `child`. Purely lexical
/// (a plain string-prefix check, never [`std::fs::canonicalize`]): it
/// changes nothing about which location the path resolves to, only how
/// it displays and serialises. The root entry itself (which is never
/// joined) is left untouched either way.
fn strip_leading_dot_slash(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix("./")) {
        Some(stripped) => PathBuf::from(stripped),
        None => p,
    }
}

/// Absolutize `dir` against the current working directory when it is
/// relative, for path-collision comparison against the registry (which
/// always stores absolutized paths). Never canonicalized — delegates to
/// [`paths::absolutize`], the shared cwd-join policy that supersedes
/// this function's own former duplicate implementation, so a discovered
/// path that does not (yet) exist under its canonical form still
/// compares correctly.
fn absolutize_for_comparison(dir: &Path) -> Result<PathBuf> {
    paths::absolutize(dir)
}

/// Derive the auto-name for a candidate directory: its basename, or the
/// full display path when a basename cannot be extracted (e.g. `path`
/// is `.` or `/`).
fn derive_name(dir: &Path) -> String {
    dir.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| dir.display().to_string())
}

/// Scan `path` for umbod project roots and classify each one against
/// `registry`. `jobs` is the recursive walker's thread count (ignored
/// when `recursive` is `false`); `counters`, when `Some`, is updated
/// live for a concurrently running progress line — see
/// [`candidate_dirs`].
///
/// # Errors
///
/// Returns an error if `path` does not exist or is not a directory (a
/// typo'd or missing path must be a clear failure, not a silent empty
/// result — an EMPTY but real directory still succeeds with zero
/// candidates), or if a relative candidate path cannot be absolutized
/// for collision comparison (current working directory unresolvable).
pub(crate) fn scan_candidates(
    path: &Path,
    recursive: bool,
    jobs: usize,
    counters: Option<&ProgressCounters>,
    registry: &ProjectRegistry,
) -> Result<Vec<DiscoverCandidateView>> {
    paths::require_existing_dir(path).map_err(|e| UmbodError::NotFound(e.to_string()))?;

    let mut claimed_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();

    for dir in candidate_dirs(path, recursive, jobs, counters) {
        if !is_umbod_project(&dir) {
            continue;
        }

        let name = derive_name(&dir);

        // Invalid-name check runs BEFORE any collision lookup: a
        // basename that fails `validate_slug` would make
        // `ProjectRegistry::add` itself fail, and that must never abort
        // the whole `--confirm` batch mid-loop (see the module docs).
        let action = if validate_slug(&name).is_err() {
            CandidateAction::SkipInvalidName {
                reason: format!(
                    "basename `{name}` is not a valid project name (must match {SLUG_PATTERN})"
                ),
            }
        } else {
            let abs_path = absolutize_for_comparison(&dir)?;
            if let Some(existing) = registry.get(&name) {
                CandidateAction::SkipCollision {
                    reason: format!(
                        "name `{name}` already registered (-> {})",
                        existing.path.display()
                    ),
                }
            } else if let Some(existing_name) = registry
                .list()
                .find(|(_, entry)| entry.path == abs_path)
                .map(|(n, _)| n.to_owned())
            {
                CandidateAction::SkipCollision {
                    reason: format!("path already registered as `{existing_name}`"),
                }
            } else if claimed_names.contains(&name) {
                CandidateAction::SkipCollision {
                    reason: format!(
                        "name `{name}` already claimed by another candidate in this scan"
                    ),
                }
            } else {
                claimed_names.insert(name.clone());
                CandidateAction::Add
            }
        };

        out.push(DiscoverCandidateView {
            name,
            path: dir,
            action,
        });
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Handle `umbod discover`.
///
/// `confirm == false` (the default) previews the scan without touching
/// the registry. `confirm == true` registers every non-collision
/// candidate and saves the registry once (atomic write, via
/// [`ProjectRegistry::save`]).
///
/// Every `Add` candidate has already passed `validate_slug` and every
/// collision check in [`scan_candidates`], so [`ProjectRegistry::add`]
/// is not expected to ever fail here. Defensively, though, if it EVER
/// does (a future invariant this function doesn't know about), that
/// one candidate is demoted to a skip with the error as its reason and
/// the batch continues — a surprising failure on one candidate must
/// never abort the whole run bare (no `save()`, no rendered view, every
/// sibling candidate silently lost).
///
/// `jobs`: the raw `-j/--jobs` flag value. `None` (the flag omitted)
/// resolves to [`default_jobs`]; `Some(0)` is rejected here rather than
/// by clap's own range validation, so it surfaces as `E_ARGUMENT`/8 per
/// `docs/cli.md` §3's "numeric flag out of range" convention instead of
/// clap's usage-error exit code 2.
///
/// # Errors
///
/// Returns an error if `jobs` is `Some(0)`, if `path` does not exist or
/// is not a directory, if the registry cannot be loaded or saved, if a
/// discovered path cannot be absolutized for collision comparison, or
/// if writing the rendered output fails.
pub fn run(
    path: PathBuf,
    recursive: bool,
    jobs: Option<u16>,
    confirm: bool,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let jobs = match jobs {
        Some(n) if n == 0 || usize::from(n) > MAX_JOBS => {
            return Err(UmbodError::InvalidArgument(format!(
                "--jobs must be between 1 and {MAX_JOBS}, got {n}"
            ))
            .into());
        }
        Some(n) => usize::from(n),
        None => default_jobs(),
    };
    let dry_run = !confirm;

    let mut registry = ProjectRegistry::load().context("failed to load project registry")?;

    // A progress line only ever makes sense for `--recursive` (the
    // non-recursive scan is one `read_dir`, over before a human could
    // read anything), only in human mode (never `--json`/`--format
    // llm`), and only when stderr is a real TTY — piped or redirected
    // stderr must stay at zero bytes.
    let progress_enabled = recursive && mode == OutputMode::Human && std::io::stderr().is_terminal();
    let counters = ProgressCounters::default();
    let progress = ProgressLine::start(progress_enabled, {
        let counters = counters.clone();
        move || {
            let dirs = counters.dirs_visited.load(Ordering::Relaxed);
            let projects = counters.projects_found.load(Ordering::Relaxed);
            format!(
                "scanning: {} dirs, {} projects found",
                group_thousands(dirs),
                group_thousands(projects)
            )
        }
    });

    let scan_result = scan_candidates(&path, recursive, jobs, Some(&counters), &registry)
        .with_context(|| format!("failed to scan `{}` for umbod project roots", path.display()));

    // Erase the progress line — on the success path AND on every error
    // path — before anything else is written, so a scan failure's own
    // error message (via `main.rs`'s `format_error`) is never printed
    // underneath a still-live `scanning: ...` line.
    progress.finish();

    let mut candidates = scan_result?;

    if confirm {
        for candidate in &mut candidates {
            if matches!(candidate.action, CandidateAction::Add) {
                if let Err(err) = registry.add(&candidate.name, candidate.path.clone()) {
                    // See the defensive note above: demote rather than
                    // abort so every sibling candidate still gets
                    // processed and the view still renders.
                    candidate.action = CandidateAction::SkipCollision {
                        reason: format!("registration failed unexpectedly: {err}"),
                    };
                }
            }
        }
        registry.save().context("failed to save project registry")?;
    }

    let view = DiscoverView { candidates, dry_run };

    emit_view(&view, || view.to_document(), mode, color, &mut std::io::stdout())
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::color::ColorConfig;
    use crate::ux::render::doc::RETIRED_GLYPHS;
    use crate::ux::render::human::HumanRenderer;

    #[test]
    fn group_thousands_inserts_commas_every_three_digits() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_000), "1,000");
        assert_eq!(group_thousands(48_213), "48,213");
        assert_eq!(group_thousands(1_234_567), "1,234,567");
    }

    fn add_view(name: &str, path: &str) -> DiscoverCandidateView {
        DiscoverCandidateView {
            name: name.to_owned(),
            path: PathBuf::from(path),
            action: CandidateAction::Add,
        }
    }

    fn skip_view(name: &str, path: &str, reason: &str) -> DiscoverCandidateView {
        DiscoverCandidateView {
            name: name.to_owned(),
            path: PathBuf::from(path),
            action: CandidateAction::SkipCollision {
                reason: reason.to_owned(),
            },
        }
    }

    #[test]
    fn to_document_empty_candidates_yields_empty_block() {
        let view = DiscoverView {
            candidates: vec![],
            dry_run: true,
        };
        let doc = view.to_document();
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Empty(_))));
    }

    #[test]
    fn to_document_has_table_with_one_row_per_candidate() {
        let view = DiscoverView {
            candidates: vec![add_view("alpha", "/root/alpha"), skip_view("beta", "/root/beta", "already registered")],
            dry_run: true,
        };
        let doc = view.to_document();
        let table = doc.blocks.iter().find_map(|b| match b {
            Block::Section { blocks, .. } => blocks.iter().find_map(|inner| match inner {
                Block::Table { rows, .. } => Some(rows.clone()),
                _ => None,
            }),
            _ => None,
        });
        let rows = table.expect("expected a Table block nested in a Section");
        assert_eq!(rows.len(), 2, "one row per candidate");
    }

    #[test]
    fn to_document_skip_reason_uses_severity_warn_not_glyph() {
        let view = DiscoverView {
            candidates: vec![skip_view("beta", "/root/beta", "name already registered")],
            dry_run: true,
        };
        let doc = view.to_document();
        let found = doc.blocks.iter().any(|b| match b {
            Block::Section { blocks, .. } => blocks.iter().any(|inner| match inner {
                Block::Table { rows, .. } => rows.iter().any(|row| {
                    row.iter().any(|f| {
                        matches!(
                            f,
                            Field::Severity {
                                severity: Severity::Warn,
                                text,
                            } if text.contains("name already registered")
                        )
                    })
                }),
                _ => false,
            }),
            _ => false,
        });
        assert!(found, "skip reason must render as Field::Severity(Warn), not a glyph");

        let rendered = HumanRenderer::new(&ColorConfig::disabled()).render(&doc);
        for &g in RETIRED_GLYPHS {
            assert!(!rendered.contains(g), "retired glyph `{g}` must not appear: {rendered}");
        }
    }

    #[test]
    fn to_document_dry_run_title_mentions_confirm() {
        let view = DiscoverView {
            candidates: vec![add_view("alpha", "/root/alpha")],
            dry_run: true,
        };
        let doc = view.to_document();
        assert!(doc.title.as_deref().unwrap_or("").contains("--confirm"));
    }

    #[test]
    fn to_document_summary_counts_added_and_skipped() {
        let view = DiscoverView {
            candidates: vec![
                add_view("alpha", "/root/alpha"),
                skip_view("beta", "/root/beta", "x"),
                skip_view("gamma", "/root/gamma", "y"),
            ],
            dry_run: false,
        };
        let doc = view.to_document();
        let has_summary = doc
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Paragraph(p) if p.contains('1') && p.contains('2')));
        assert!(has_summary, "summary must count 1 added and 2 skipped: {:?}", doc.blocks);
    }

    #[test]
    fn derive_name_uses_basename() {
        assert_eq!(derive_name(Path::new("/some/root/my-project")), "my-project");
    }

    #[test]
    fn candidate_dirs_non_recursive_includes_self_and_immediate_children_only() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("child-a")).unwrap();
        std::fs::create_dir_all(root.join("child-b/grandchild")).unwrap();

        let dirs = candidate_dirs(root, false, 1, None);
        assert!(dirs.contains(&root.to_path_buf()), "must include the root itself");
        assert!(dirs.contains(&root.join("child-a")));
        assert!(dirs.contains(&root.join("child-b")));
        assert!(
            !dirs.iter().any(|d| d.ends_with("grandchild")),
            "non-recursive must not descend past immediate children: {dirs:?}"
        );
    }

    #[test]
    fn candidate_dirs_recursive_includes_grandchildren() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("child-a/grandchild")).unwrap();

        let dirs = candidate_dirs(root, true, 1, None);
        assert!(
            dirs.iter().any(|d| d.ends_with("grandchild")),
            "recursive must reach grandchildren: {dirs:?}"
        );
    }

    #[test]
    fn candidate_dirs_recursive_skips_hidden_directories() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join(".git/inner")).unwrap();

        let dirs = candidate_dirs(root, true, 1, None);
        assert!(
            !dirs.iter().any(|d| d.to_string_lossy().contains(".git")),
            "recursive walk must skip dot-prefixed directories: {dirs:?}"
        );
    }

    /// SHOULD-FIX #2 regression guard: the non-recursive mode must agree
    /// with the recursive mode on hidden-directory exclusion over the
    /// same tree — previously non-recursive used a bare `read_dir` with
    /// no dot-filter at all.
    #[test]
    fn candidate_dirs_non_recursive_skips_hidden_directories() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join(".hidden-dir")).unwrap();
        std::fs::create_dir_all(root.join("visible-dir")).unwrap();

        let dirs = candidate_dirs(root, false, 1, None);
        assert!(
            !dirs.iter().any(|d| d.ends_with(".hidden-dir")),
            "non-recursive must also skip dot-prefixed immediate children: {dirs:?}"
        );
        assert!(dirs.iter().any(|d| d.ends_with("visible-dir")));
    }

    /// SHOULD-FIX #3 regression guard: the recursive walk must not
    /// descend into a directory literally named `__threads__`, so
    /// anything nested inside one project's own topics tree (e.g. a
    /// stray backup/clone) can never surface as a separate candidate.
    #[test]
    fn candidate_dirs_recursive_does_not_descend_into_threads_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        // A project at `root/parent` whose own `__threads__/some-topic`
        // itself contains a `__threads__` dir (the "sneaky nested
        // clone" shape from the leaf report).
        std::fs::create_dir_all(root.join("parent/__threads__/some-topic/__threads__")).unwrap();

        let dirs = candidate_dirs(root, true, 1, None);
        assert!(
            dirs.contains(&root.join("parent")),
            "the project root itself must still be visited: {dirs:?}"
        );
        assert!(
            !dirs.iter().any(|d| d.ends_with("some-topic")),
            "must never descend past a `__threads__` boundary: {dirs:?}"
        );
        assert!(
            !dirs
                .iter()
                .any(|d| d.to_string_lossy().contains("some-topic/__threads__")),
            "the nested clone at some-topic/__threads__ must never be walked: {dirs:?}"
        );
    }

    /// A legitimately independent nested project living OUTSIDE any
    /// `__threads__` (a sibling directory, not a descendant of the
    /// parent's own `__threads__/`) must still be discovered — the
    /// `__threads__`-boundary prune must not be over-broad.
    #[test]
    fn scan_candidates_recursive_still_finds_independent_nested_project_outside_threads_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("parent/__threads__")).unwrap();
        std::fs::create_dir_all(root.join("parent/child/__threads__")).unwrap();

        let registry = ProjectRegistry::default();
        let candidates = scan_candidates(root, true, 1, None, &registry).expect("scan");

        assert!(
            candidates.iter().any(|c| c.name == "parent"),
            "parent must still be discovered: {candidates:?}"
        );
        assert!(
            candidates.iter().any(|c| c.name == "child"),
            "an independent nested project outside __threads__ must still be discovered: {candidates:?}"
        );
    }

    #[test]
    fn strip_leading_dot_slash_removes_cosmetic_dot_prefix() {
        assert_eq!(
            strip_leading_dot_slash(PathBuf::from("./child")),
            PathBuf::from("child")
        );
        // A bare "." (no trailing slash) is left untouched — it is the
        // scan root itself, never a joined child path.
        assert_eq!(strip_leading_dot_slash(PathBuf::from(".")), PathBuf::from("."));
        assert_eq!(
            strip_leading_dot_slash(PathBuf::from("/abs/path")),
            PathBuf::from("/abs/path")
        );
    }

    #[test]
    fn scan_candidates_finds_umbod_project_and_skips_plain_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("proj-a/__threads__")).unwrap();
        std::fs::create_dir_all(root.join("plain-dir")).unwrap();

        let registry = ProjectRegistry::default();
        let candidates = scan_candidates(root, false, 1, None, &registry).expect("scan");

        let found_proj_a = candidates.iter().any(|c| c.name == "proj-a");
        let found_plain = candidates.iter().any(|c| c.name == "plain-dir");
        assert!(found_proj_a, "proj-a must be a candidate: {candidates:?}");
        assert!(!found_plain, "plain-dir must be excluded (no __threads__): {candidates:?}");
    }

    #[test]
    fn scan_candidates_skips_name_collision_with_registry() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("proj-a/__threads__")).unwrap();

        // Registered under a DIFFERENT real path from `root/proj-a` — the
        // collision this test exercises is purely about the *name*
        // `proj-a` already being registered, regardless of where it
        // points. `ProjectRegistry::add` now requires the seeded path to
        // exist and look like an umbod project, so this can no longer be
        // a fictional `/elsewhere`.
        let elsewhere = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(elsewhere.path().join("__threads__")).unwrap();

        let mut registry = ProjectRegistry::default();
        registry
            .add("proj-a", elsewhere.path().to_path_buf())
            .expect("seed registry");

        let candidates = scan_candidates(root, false, 1, None, &registry).expect("scan");
        let candidate = candidates.iter().find(|c| c.name == "proj-a").expect("candidate present");
        assert!(
            matches!(candidate.action, CandidateAction::SkipCollision { .. }),
            "name collision must be skipped: {candidate:?}"
        );
    }

    /// BLOCKER regression guard: a directory whose basename fails
    /// `validate_slug` must be classified `SkipInvalidName`, not `Add`
    /// — the whole point being that a batch `--confirm` must never
    /// abort mid-loop on `ProjectRegistry::add`'s own slug validation.
    /// A valid sibling directory in the same scan must be unaffected.
    #[test]
    fn scan_candidates_skips_invalid_basename_and_still_finds_valid_sibling() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("MyProject/__threads__")).unwrap();
        std::fs::create_dir_all(root.join("valid-proj/__threads__")).unwrap();

        let registry = ProjectRegistry::default();
        let candidates = scan_candidates(root, false, 1, None, &registry).expect("scan");

        let invalid = candidates
            .iter()
            .find(|c| c.name == "MyProject")
            .expect("MyProject must still appear as a candidate, just skipped");
        assert!(
            matches!(invalid.action, CandidateAction::SkipInvalidName { .. }),
            "invalid basename must be SkipInvalidName, not Add: {invalid:?}"
        );
        if let CandidateAction::SkipInvalidName { reason } = &invalid.action {
            assert!(
                reason.contains("not a valid project name"),
                "reason must explain the invalid-name skip: {reason:?}"
            );
        }

        let valid = candidates
            .iter()
            .find(|c| c.name == "valid-proj")
            .expect("valid-proj must be discovered");
        assert!(
            matches!(valid.action, CandidateAction::Add),
            "the valid sibling must still be queued to Add: {valid:?}"
        );
    }

    /// SHOULD-FIX #5 regression guard: a nonexistent path must be a
    /// clear error, not a silent empty result.
    #[test]
    fn scan_candidates_errors_on_nonexistent_path() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing = tmp.path().join("does-not-exist");

        let registry = ProjectRegistry::default();
        let err = scan_candidates(&missing, false, 1, None, &registry).expect_err("missing path must error");
        assert!(
            err.to_string().contains("does not exist"),
            "error must explain the path is missing: {err}"
        );
    }

    /// SHOULD-FIX #5 regression guard: a path that exists but is a
    /// plain file (not a directory) must also be a clear error.
    #[test]
    fn scan_candidates_errors_on_file_path() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file_path = tmp.path().join("just-a-file.txt");
        std::fs::write(&file_path, b"not a directory").unwrap();

        let registry = ProjectRegistry::default();
        let err = scan_candidates(&file_path, false, 1, None, &registry).expect_err("file path must error");
        assert!(
            err.to_string().contains("not a directory"),
            "error must explain the path is not a directory: {err}"
        );
    }

    /// SHOULD-FIX #5 regression guard: an EMPTY but real directory is
    /// NOT an error — it is indistinguishable from "found nothing"
    /// only in that both yield zero candidates, but neither should
    /// raise an error path.
    #[test]
    fn scan_candidates_succeeds_on_empty_directory_with_zero_candidates() {
        let tmp = tempfile::tempdir().expect("tempdir");

        let registry = ProjectRegistry::default();
        let candidates = scan_candidates(tmp.path(), false, 1, None, &registry).expect("empty dir must not error");
        assert!(candidates.is_empty(), "empty dir must yield zero candidates: {candidates:?}");
    }

    // -----------------------------------------------------------------
    // Parity oracle and suite (discover_parallel_walk leaf, Step 1)
    // -----------------------------------------------------------------

    /// Test-only oracle: a byte-for-byte copy of the pre-parallel
    /// recursive-walk branch of `candidate_dirs` (`walkdir`, including
    /// `strip_leading_dot_slash` and the final `sort()`), deliberately
    /// left un-refactored so [`parity`] has a fixed point to check the
    /// parallel walker (`candidate_dirs_recursive`) against. If a
    /// future change to the real recursive branch is not mirrored here,
    /// this oracle silently stops being "the v0.9.2 behavior" — that
    /// tradeoff is accepted because the alternative (deriving the
    /// oracle from the same code under test) would make the parity
    /// suite unable to catch a regression in that code.
    fn reference_candidate_dirs(path: &Path) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let walker = WalkDir::new(path).into_iter().filter_entry(|entry| {
            entry.depth() == 0
                || entry
                    .file_name()
                    .to_str()
                    .is_none_or(|s| !s.starts_with('.') && s != THREADS_DIR)
        });
        for entry in walker.filter_map(std::result::Result::ok) {
            if entry.file_type().is_dir() {
                dirs.push(strip_leading_dot_slash(entry.into_path()));
            }
        }
        dirs.sort();
        dirs
    }

    /// Pins `candidate_dirs_recursive` (the `ignore`-backed parallel
    /// walk introduced by Step 2) against [`reference_candidate_dirs`]
    /// (the retained walkdir oracle) across every `-j` value the CLI
    /// can be asked for. Every fixture here mirrors a locked walk-
    /// semantics rule from the campaign README's Gotchas: never prune
    /// the root, prune dot-prefixed dirs and `__threads__` below it,
    /// never follow a non-root symlink, skip unreadable subtrees
    /// silently, and strip a cosmetic leading `./`.
    mod parity {
        use super::*;

        /// `-j` values the CLI exposes; every fixture below must agree
        /// with the oracle at all four, not just the default.
        const JOBS: [usize; 4] = [1, 2, 4, 8];

        /// Assert `candidate_dirs_recursive(root, jobs)` equals
        /// [`reference_candidate_dirs`] for every value in [`JOBS`].
        fn assert_parity(root: &Path) {
            let expected = reference_candidate_dirs(root);
            for &jobs in &JOBS {
                let actual = candidate_dirs_recursive(root, jobs, None);
                assert_eq!(
                    actual, expected,
                    "candidate_dirs_recursive(_, {jobs}) diverged from the walkdir oracle for {root:?}"
                );
            }
        }

        /// Fixture 1: a project root nested inside another project's
        /// non-`__threads__` subdirectory — both must surface as
        /// directories in the walk (candidate *filtering* happens one
        /// layer up, in `scan_candidates`; this only pins the walk
        /// itself).
        #[test]
        fn parity_nested_projects() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            std::fs::create_dir_all(root.join("parent/__threads__")).unwrap();
            std::fs::create_dir_all(root.join("parent/child/__threads__")).unwrap();
            assert_parity(root);
        }

        /// Fixture 2: `__threads__/child/__threads__` must not surface
        /// `__threads__/child` as a walked directory.
        #[test]
        fn parity_threads_pruning() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            std::fs::create_dir_all(root.join("parent/__threads__/some-topic/__threads__")).unwrap();
            assert_parity(root);
        }

        /// Fixture 3: dot-dirs below the root are pruned (`.git`,
        /// `.venv/x/__threads__`).
        #[test]
        fn parity_dot_dirs_pruned() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            std::fs::create_dir_all(root.join(".git/inner")).unwrap();
            std::fs::create_dir_all(root.join(".venv/x/__threads__")).unwrap();
            std::fs::create_dir_all(root.join("visible")).unwrap();
            assert_parity(root);
        }

        /// Fixture 4: the ROOT itself dot-prefixed (e.g.
        /// `tmp/.hidden-root`) must still be walked — the dot-prune
        /// rule only applies BELOW the root.
        #[test]
        fn parity_dot_root_walked() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let hidden_root = tmp.path().join(".hidden-root");
            std::fs::create_dir_all(hidden_root.join("child")).unwrap();
            assert_parity(&hidden_root);
        }

        /// Fixture 5: a symlink to a directory BELOW the root is never
        /// followed and never listed as a candidate directory itself.
        #[test]
        fn parity_symlink_not_followed() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            std::fs::create_dir_all(root.join("real-dir/inner")).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(root.join("real-dir"), root.join("link-to-real"))
                .expect("symlink");
            assert_parity(root);
        }

        /// Fixture 6: the ROOT given AS a symlink to a directory.
        /// `walkdir` has a dedicated `follow_root_links` option
        /// (default `true` — see `WalkDir::new`'s defaults) that always
        /// resolves a symlinked root regardless of the (also-default
        /// `false`) `follow_links` setting; per `ignore` 0.4.33's
        /// `walk.rs`, the root path is likewise always resolved via
        /// `fs::metadata` (which follows symlinks) when the walk's
        /// initial work item is constructed (`DirEntryRaw::from_path`,
        /// called unconditionally for every root, independent of
        /// `WalkBuilder::follow_links`). Both walkers therefore already
        /// agree on a symlinked root with no extra resolution code —
        /// this test pins that agreement rather than assuming it.
        #[test]
        fn parity_symlink_root() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let target = tmp.path().join("target-dir");
            std::fs::create_dir_all(target.join("child")).unwrap();
            let link = tmp.path().join("root-link");
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &link).expect("symlink");
            assert_parity(&link);
        }

        /// Fixture 7: an unreadable subdirectory (`chmod 000`) is
        /// skipped silently — its own entry is still listed (both
        /// walkers list a directory before attempting to descend into
        /// it), but nothing inside it surfaces, and siblings are still
        /// found. Permissions are restored by a drop guard so a failed
        /// assertion (or the tempdir's own cleanup) never leaves a
        /// `chmod 000` directory behind.
        #[test]
        fn parity_unreadable_subdir_skipped() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            let locked = root.join("locked");
            std::fs::create_dir_all(&locked).unwrap();
            std::fs::create_dir_all(root.join("sibling")).unwrap();

            struct RestorePerms(PathBuf, std::fs::Permissions);
            impl Drop for RestorePerms {
                fn drop(&mut self) {
                    // Best-effort: we are potentially already on an
                    // unwind path (a failed `assert_parity`), so a
                    // second failure here must not panic-in-panic.
                    let _ = std::fs::set_permissions(&self.0, self.1.clone());
                }
            }

            #[cfg(unix)]
            let _restore = {
                use std::os::unix::fs::PermissionsExt;
                let original = std::fs::metadata(&locked).unwrap().permissions();
                std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))
                    .expect("chmod 000");
                RestorePerms(locked.clone(), original)
            };

            assert_parity(root);
        }

        /// Fixture 8: a relative root (`.` / `./sub`) — the cosmetic
        /// `./` stripping must be identical between walkers.
        ///
        /// Deliberately does NOT use `tempfile::tempdir()` (an absolute
        /// OS-temp path) as the walk root: making a *relative* path
        /// resolve into it would need `std::env::set_current_dir`,
        /// which mutates process-global state that `cargo test`'s
        /// default multi-threaded runner shares across every test in
        /// this binary — the same hazard `crate::config::ENV_GUARD`
        /// exists to serialize for `UMBOD_CONFIG_DIR`/env-var tests, and
        /// there is no equivalent guard for `current_dir` in this crate
        /// (confirmed by search: no other test calls
        /// `set_current_dir`). Chdir-ing here without one could corrupt
        /// any concurrently-running test that resolves a relative path
        /// against the real cwd (e.g. `crate::paths::absolutize`).
        /// Instead this creates its fixture directly under the crate's
        /// own — stable, never-chdir'd — working directory (under
        /// `target/`, which is always writable and gitignored) and
        /// passes a literal `./`-prefixed path, exercising the exact
        /// string-prefix case `strip_leading_dot_slash` targets without
        /// touching process-global state.
        #[test]
        fn parity_relative_root_stripping() {
            let unique = format!("target/tmp-discover-relative-parity-{}", std::process::id());
            let root_owned = PathBuf::from(&unique);
            std::fs::create_dir_all(root_owned.join("sub/child")).expect("create fixture under target/");

            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
            let _cleanup = Cleanup(root_owned.clone());

            let dot_root = PathBuf::from(format!("./{unique}"));
            let dot_sub_root = PathBuf::from(format!("./{unique}/sub"));

            assert_parity(&dot_root);
            assert_parity(&dot_sub_root);

            // Confirm the stripping actually happened, not merely that
            // both walkers agree on some (possibly still `./`-prefixed)
            // path.
            for jobs in JOBS {
                for p in candidate_dirs_recursive(&dot_root, jobs, None) {
                    assert!(
                        !p.to_string_lossy().starts_with("./"),
                        "leading `./` must be stripped: {p:?}"
                    );
                }
            }
        }

        /// Fixture 9: a wide tree (200 sibling dirs x 3 levels) so
        /// thread interleaving across workers actually happens for
        /// `-j` > 1.
        #[test]
        fn parity_wide_tree() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path();
            for i in 0..200 {
                let base = root.join(format!("branch-{i:03}"));
                std::fs::create_dir_all(base.join("level-2/level-3")).unwrap();
            }
            assert_parity(root);
        }
    }
}
