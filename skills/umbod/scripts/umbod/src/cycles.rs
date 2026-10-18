//! Cycle directory lifecycle: numbering, latest-cycle lookup, mtime, dir
//! creation, orphan detection.
//!
//! A *cycle* is one LLM-driven turn on a single topic, persisted as a
//! directory `__threads__/<slug>/cycles/cycle-NNN/` (zero-padded to three
//! digits). Cycles are append-only: once `umbod finish-cycle` writes the
//! per-cycle artifacts (HANDOFF / WORKLOG / ARTIFACTS) and stamps the
//! `cycle/<slug>/<NNN>` lightweight tag, the directory must never be
//! edited again. The protocol guarantees this so `git checkout
//! cycle/<slug>/<NNN>` reproduces the cycle byte-for-byte.
//!
//! Step 1 — cycle directory lifecycle:
//! - [`next_cycle_number`] / [`latest_cycle`] — index the existing dirs.
//! - [`last_cycle_mtime`] — mtime of `cycle-(max)/HANDOFF.md` for the
//!   `umbod next` ranking input.
//! - [`create_cycle_dir`] — create `cycle-NNN/`; refuse to clobber.
//! - [`cycle_seal`] — classify a cycle as open, finalized or
//!   committed-unsealed from git facts, without requiring its
//!   `cycle/<slug>/<N>` tag (tags are local refs and are not pushed by
//!   default, so a clone may lack them).
//! - [`detect_orphan_cycle`] — find an *open* latest cycle dir (no close
//!   commit, no tag).
//! - [`detect_untagged_finalized_cycle`] — find a finalized latest cycle
//!   whose tag is absent.
//!
//! Step 2 — HANDOFF / ARTIFACTS / WORKLOG writers:
//! - [`HandoffFrontmatter`] — typed YAML frontmatter for HANDOFF.md.
//! - [`Outcome`] — re-export of [`crate::cli::CycleOutcome`] so the
//!   library and CLI agree on the closed set without duplication.
//! - [`FinishCycleArgs`] — typed library-level arguments to
//!   [`write_cycle_files`].
//! - [`write_cycle_files`] — atomic writer for the three per-cycle files,
//!   followed by a best-effort read-only chmod for immutability.
//! - [`validate_handoff`] — re-parse + schema-check.
//!
//! Step 3 — Cycle directory immutability hash:
//! - [`compute_cycle_dir_hash`] — SHA-256 over the three per-cycle files
//!   in fixed read order.
//! - [`store_cycle_hash`] / [`load_cycle_hash`] — persist via
//!   `refs/umbod/cycle-hashes/<slug>/<NNN>` (a tree-only commit whose
//!   message contains the hex digest). Mirrors the snapshot-ref idiom
//!   in [`crate::git_ops::write_pi_snapshot`].
//! - [`check_cycle_immutability`] — recompute and compare; surface
//!   [`CyclesError::ImmutabilityDrift`] on mismatch.
//!
//! Concurrent-PI-edit drift detection has been removed. Earlier
//! versions of this module surfaced a `DriftReport` /
//! `detect_concurrent_pi_edit*` family that gated `umbod finish-cycle`
//! on the begin-cycle PI snapshot. The walkthrough cycle-0 work
//! determined that PI co-edits during a cycle are out-of-protocol;
//! the begin-cycle snapshot ref is still written and remains
//! load-bearing for `umbod diff`'s after-the-fact reconciliation, but
//! is no longer consulted as a finish-cycle gate.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use git2::{Oid, Repository};
use serde::{Deserialize, Serialize};

use crate::commits::{format_message, CommitType};
use crate::git_ops::{cycle_tag_name, list_cycle_tags, GitOpsError};
use crate::topics::Topic;

/// Re-export of the CLI's [`crate::cli::CycleOutcome`] under the
/// library-level name [`Outcome`]. The leaf spec asks for a single
/// canonical enum; mirroring via type alias keeps `cli.rs` as the one
/// source of truth (clap-derived `ValueEnum`, serde kebab-case
/// `rename_all`) and lets cycle-module callers spell the type as
/// `Outcome` per the design plan's HANDOFF schema field name.
pub type Outcome = crate::cli::CycleOutcome;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Failure modes for the cycle-lifecycle surface.
// EXHAUSTIVE: every external failure path the cycle module exposes is
// enumerated below. New variants signal a protocol-visible addition
// (e.g. immutability-hash drift in Step 3, concurrent-edit detection in
// Step 4).
#[derive(Debug, thiserror::Error)]
pub enum CyclesError {
    /// I/O failure reading or writing under the cycles directory.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Path that was being read or written.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Caller-supplied cycle number conflicts with an on-disk directory
    /// that already exists.
    #[error("cycle directory `{path}` already exists; cycles are append-only")]
    CycleDirExists {
        /// Path that already existed.
        path: String,
    },
    /// Cycle directory has been hand-edited after `finish-cycle` finalized
    /// its hash. Surfaces a precise diagnostic so the PI can audit the
    /// drift.
    #[error("cycle dir immutability violation at `{path}`: {message}")]
    ImmutabilityDrift {
        /// Cycle directory path that drifted.
        path: String,
        /// Human-readable diagnostic (which file changed, expected vs
        /// observed digest).
        message: String,
    },
    /// Frontmatter validation failed (Step 2 writers).
    #[error("invalid HANDOFF frontmatter at `{path}`: {message}")]
    InvalidHandoff {
        /// Path to the HANDOFF.md that failed validation.
        path: String,
        /// Human-readable diagnostic.
        message: String,
    },
    /// `serde_yaml` rejected a frontmatter block (Step 2 writers).
    #[error("YAML error on `{path}`: {source}")]
    Yaml {
        /// Path to the file containing malformed YAML.
        path: String,
        /// Underlying serde_yaml error.
        #[source]
        source: serde_yaml::Error,
    },
    /// The per-topic cycle lock is held by another process (an in-flight
    /// `finish-cycle`, typically).
    #[error("cycle lock `{path}` is held by another umbod process")]
    LockHeld {
        /// Path of the lock file.
        path: String,
        /// The `flock` failure.
        #[source]
        source: std::io::Error,
    },
    /// Underlying `git_ops` failure (tag enumeration, snapshot ref read).
    #[error(transparent)]
    GitOps(#[from] GitOpsError),
}

/// Result alias for fallible operations in this module.
pub type CyclesResult<T> = std::result::Result<T, CyclesError>;

fn io_err(path: &std::path::Path, source: std::io::Error) -> CyclesError {
    CyclesError::Io {
        path: path.display().to_string(),
        source,
    }
}

// ---------------------------------------------------------------------------
// Cycle dir name helpers
// ---------------------------------------------------------------------------

/// Format the canonical zero-padded cycle directory basename.
///
/// Zero-pads to three digits for `n < 1000`; uses the natural width for
/// `n >= 1000`. This matches the protocol's `cycle-001` … `cycle-999`,
/// `cycle-1000` progression and the [`crate::git_ops::cycle_tag_name`]
/// scheme.
#[must_use]
pub fn cycle_dir_name(n: u32) -> String {
    format!("cycle-{n:03}")
}

/// Path to `<topic_root>/cycles/cycle-NNN/`.
#[must_use]
pub fn cycle_dir_path(topic: &Topic, n: u32) -> PathBuf {
    topic.cycles_dir.join(cycle_dir_name(n))
}

/// Canonical WORKLOG.md skeleton, embedded at compile time.
///
/// Carries `{{slug}}` / `{{cycle}}` placeholders substituted by
/// [`render_worklog_template`]. Kept as a standalone asset (rather than
/// an inline string literal) so the skeleton's prose can be edited
/// without touching Rust source.
const WORKLOG_TEMPLATE_ASSET: &str = include_str!("assets/worklog_template.md");

/// Render the canonical WORKLOG.md skeleton for `slug` / `cycle_n`.
///
/// Substitutes `{{slug}}` with `slug` verbatim and `{{cycle}}` with the
/// zero-padded cycle number using the same `{n:03}` formatting as
/// [`cycle_dir_name`], so the rendered heading reads `cycle-NNN` in
/// lockstep with the directory name. `begin-cycle` writes this to a
/// fresh cycle dir's `WORKLOG.md` (writable, not sealed); the agent
/// then fills in the section bodies during the cycle.
#[must_use]
pub fn render_worklog_template(slug: &str, cycle_n: u32) -> String {
    let cycle_str = cycle_dir_name(cycle_n)
        .strip_prefix("cycle-")
        .map_or_else(|| format!("{cycle_n:03}"), ToOwned::to_owned);
    WORKLOG_TEMPLATE_ASSET
        .replace("{{slug}}", slug)
        .replace("{{cycle}}", &cycle_str)
}

/// `true` iff `bytes` is unauthored — either empty/whitespace-only, or
/// byte-identical to the freshly rendered template for `slug` /
/// `cycle_n`.
///
/// Used to distinguish "the agent never touched WORKLOG.md this cycle"
/// from "the agent wrote something" without relying on a separate
/// sentinel file. A single extra byte (or any edit at all) flips this
/// to `false`.
#[must_use]
pub fn worklog_is_unauthored(bytes: &[u8], slug: &str, cycle_n: u32) -> bool {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return true;
    }
    bytes == render_worklog_template(slug, cycle_n).as_bytes()
}

/// Iterate `cycles/cycle-NNN/` subdirs of `topic` and return every
/// successfully-parsed cycle number.
///
/// Skips entries that are not directories or whose name does not match
/// `cycle-<u32>`. The output order is unspecified; callers that care
/// should sort.
///
/// # Errors
///
/// Returns [`CyclesError::Io`] for any non-`NotFound` directory read
/// failure. A missing `cycles/` directory is treated as "no cycles yet"
/// and yields an empty `Vec` rather than an error — first-cycle topics
/// have no `cycles/` dir on disk.
fn enumerate_cycle_numbers(topic: &Topic) -> CyclesResult<Vec<u32>> {
    let entries = match fs::read_dir(&topic.cycles_dir) {
        Ok(it) => it,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(&topic.cycles_dir, e)),
    };
    let mut out: Vec<u32> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| io_err(&topic.cycles_dir, source))?;
        let file_type = entry
            .file_type()
            .map_err(|source| io_err(&entry.path(), source))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        // BORROW: `name` is an `OsString` owned by the iterator; the
        // `to_str` borrow only feeds the `cycle-` prefix test and the
        // numeric parse, neither of which retains the slice.
        let Some(s) = name.to_str() else { continue };
        let Some(num_str) = s.strip_prefix("cycle-") else {
            continue;
        };
        let Ok(n) = num_str.parse::<u32>() else {
            continue;
        };
        out.push(n);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Step 1: cycle dir lifecycle
// ---------------------------------------------------------------------------

/// Return the next available cycle number for `topic`.
///
/// Returns `0` for first-cycle topics (no `cycles/` directory or no
/// `cycle-NNN/` subdir yet); otherwise returns `max(existing) + 1`.
///
/// Numbering is monotone across the topic's lifetime — gaps from
/// aborted cycles are *not* reused, so the cycle index is also a
/// stable identifier in HANDOFF / tag refs / snapshot refs. This
/// function sees directories only; callers that hold a repository use
/// [`allocate_cycle_number`], which also honours tags and hash refs.
///
/// # Errors
///
/// See [`enumerate_cycle_numbers`].
pub fn next_cycle_number(topic: &Topic) -> CyclesResult<u32> {
    let existing = enumerate_cycle_numbers(topic)?;
    Ok(existing.into_iter().max().map_or(0, |m| m.saturating_add(1)))
}

/// Allocate the number for a fresh cycle: one past the highest number the
/// topic has ever used, whether it survives as a directory, a
/// `cycle/<slug>/<NNN>` tag, or a local `refs/umbod/cycle-hashes/<slug>/<NNN>`
/// ref.
///
/// [`next_cycle_number`] looks at directories only. A finished cycle whose
/// directory was deleted (and the deletion committed) still owns its
/// number: its tag points at the close commit, and reusing the number
/// would create a cycle that can never be finished. `begin-cycle`
/// allocates through this function.
///
/// # Errors
///
/// - See [`enumerate_cycle_numbers`].
/// - [`CyclesError::GitOps`] for a libgit2 failure listing tags or refs.
pub fn allocate_cycle_number(topic: &Topic, repo: &Repository) -> CyclesResult<u32> {
    let mut highest: Option<u32> = enumerate_cycle_numbers(topic)?.into_iter().max();
    for (n, _) in list_cycle_tags(repo, &topic.slug)? {
        highest = highest.max(Some(n));
    }
    // Namespace of `cycle_hash_ref_name(slug, _)`: `refs/umbod/cycle-hashes/<slug>/<NNN>`.
    let hash_glob = format!("refs/umbod/cycle-hashes/{}/*", topic.slug);
    let refs = repo
        .references_glob(&hash_glob)
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    for r in refs.flatten() {
        let n = r
            .name()
            .and_then(|name| name.rsplit('/').next())
            .and_then(|tail| tail.parse::<u32>().ok());
        highest = highest.max(n);
    }
    Ok(highest.map_or(0, |m| m.saturating_add(1)))
}

/// Return the highest cycle number on disk for `topic`, or `None` when
/// no cycles have been written yet.
///
/// # Errors
///
/// See [`enumerate_cycle_numbers`].
pub fn latest_cycle(topic: &Topic) -> CyclesResult<Option<u32>> {
    let existing = enumerate_cycle_numbers(topic)?;
    Ok(existing.into_iter().max())
}

/// Return the modification time of `cycles/cycle-(max)/HANDOFF.md`, or
/// `None` if no cycle (or no HANDOFF in the latest cycle) exists.
///
/// Used by [`crate::topics::CycleClock`] / [`crate::topics::select_next_topic`]
/// to break ties within a priority tier ("oldest cycle wins").
///
/// # Errors
///
/// - [`CyclesError::Io`] for any non-`NotFound` failure stat'ing the
///   HANDOFF file. A missing HANDOFF on disk (e.g. cycle dir created
///   but `finish-cycle` never wrote it) is treated as `None`, not an
///   error — that's the orphan-cycle case handled by
///   [`detect_orphan_cycle`].
pub fn last_cycle_mtime(topic: &Topic) -> CyclesResult<Option<SystemTime>> {
    let Some(n) = latest_cycle(topic)? else {
        return Ok(None);
    };
    let handoff = cycle_dir_path(topic, n).join("HANDOFF.md");
    match fs::metadata(&handoff) {
        Ok(meta) => match meta.modified() {
            Ok(t) => Ok(Some(t)),
            // Filesystem doesn't track mtime → treat as None rather than
            // bubbling. Keeps `umbod next` selection working on exotic FSes.
            Err(_) => Ok(None),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(&handoff, e)),
    }
}

/// Create `cycles/cycle-NNN/` for `topic`. Refuses if the directory
/// already exists — cycles are append-only.
///
/// Creates `cycles/` itself if missing. Returns the absolute path of
/// the created directory so the caller can hand it directly to the
/// HANDOFF / WORKLOG / ARTIFACTS writers.
///
/// # Errors
///
/// - [`CyclesError::CycleDirExists`] when the target directory is
///   already on disk; cycles are append-only, so callers pick a fresh
///   number via [`next_cycle_number`].
/// - [`CyclesError::Io`] for any other filesystem failure (parent
///   create, mkdir).
pub fn create_cycle_dir(topic: &Topic, n: u32) -> CyclesResult<PathBuf> {
    let target = cycle_dir_path(topic, n);
    if target.exists() {
        return Err(CyclesError::CycleDirExists {
            path: target.display().to_string(),
        });
    }
    // Ensure parent `cycles/` exists; first-cycle topics will be missing it.
    fs::create_dir_all(&topic.cycles_dir).map_err(|source| io_err(&topic.cycles_dir, source))?;
    fs::create_dir(&target).map_err(|source| io_err(&target, source))?;
    Ok(target)
}

/// What git says about a cycle directory, independent of whether its
/// `cycle/<slug>/<NNN>` tag exists in this clone.
///
/// Tags are local refs that `git push` / `git clone` do not carry by
/// default, so a missing tag proves nothing about whether a cycle was
/// finished. The seal is therefore derived from the committed tree and
/// the commit graph, with the tag as one positive signal among several.
// EXHAUSTIVE: the three variants partition every cycle directory; adding
// one changes which commands may delete it, so every `match` on a seal
// must be revisited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleSeal {
    /// Not finished: HANDOFF.md / ARTIFACTS.md are not in HEAD's tree (or
    /// HEAD is unborn), and no tag exists. The only variant that may be
    /// discarded or resumed.
    Open,
    /// Finished. `tagged` says whether `cycle/<slug>/<NNN>` exists here;
    /// `close_commit` is the `chore(<slug>): close cycle-NNN` commit (the
    /// tag's target when tagged), when it can be found.
    Finalized {
        /// Whether `cycle/<slug>/<NNN>` exists in this repository.
        tagged: bool,
        /// The close commit, when one was found.
        close_commit: Option<Oid>,
    },
    /// HANDOFF.md and ARTIFACTS.md are committed in HEAD's tree, but
    /// neither a close commit, a tag nor a cycle-hash ref vouches for
    /// them. Treated as indestructible: it is not known to be open.
    CommittedUnsealed,
}

/// First seven hex digits of `oid`, the form advisories and refusals use
/// to name a commit.
#[must_use]
pub fn short_oid(oid: Oid) -> String {
    let full = oid.to_string();
    full.chars().take(7).collect()
}

/// Repo-relative path of `<topic>/cycles/cycle-NNN/<file>`, derived from
/// the canonicalized topic root and the canonicalized repository workdir.
///
/// Both sides are canonicalized because `repo.workdir()` is the resolved
/// form (macOS `/private/var/...`, symlinked project paths) while
/// `topic.root` keeps whatever spelling the caller used; a plain
/// `strip_prefix` on the raw paths fails there and would misclassify a
/// finalized cycle as open (see `inbox_ack.rs`'s note on the same trap).
///
/// Returns `None` when the workdir is absent (bare repository), either
/// path cannot be canonicalized, or the topic is not under the workdir.
#[must_use]
pub fn cycle_rel_path(topic: &Topic, repo: &Repository, n: u32, file: &str) -> Option<PathBuf> {
    let workdir = fs::canonicalize(repo.workdir()?).ok()?;
    let root = fs::canonicalize(&topic.root).ok()?;
    let topic_rel = root.strip_prefix(&workdir).ok()?;
    let cycles_rel = topic
        .cycles_dir
        .strip_prefix(&topic.root)
        .unwrap_or_else(|_| Path::new("cycles"));
    Some(topic_rel.join(cycles_rel).join(cycle_dir_name(n)).join(file))
}

/// Read the bytes of `rel_path` as recorded in HEAD's committed tree.
///
/// Returns `Ok(None)` when HEAD is unborn (nothing is committed) or HEAD
/// has no such entry.
///
/// # Errors
///
/// - [`CyclesError::GitOps`] for any libgit2 failure other than an
///   unborn HEAD or the entry not existing, or when the entry is not a
///   blob.
pub(crate) fn read_head_blob(repo: &Repository, rel_path: &Path) -> CyclesResult<Option<Vec<u8>>> {
    let head = match repo.head() {
        Ok(head) => head,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(None),
        Err(e) => return Err(CyclesError::GitOps(e.into())),
    };
    let head_tree = head
        .peel_to_tree()
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    let Ok(entry) = head_tree.get_path(rel_path) else {
        return Ok(None);
    };
    let object = entry
        .to_object(repo)
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    let blob = object.as_blob().ok_or_else(|| {
        CyclesError::GitOps(GitOpsError::Invalid(format!(
            "`{}` at HEAD is not a blob",
            rel_path.display()
        )))
    })?;
    Ok(Some(blob.content().to_vec()))
}

/// Find the `chore(<slug>): close cycle-NNN` commit for `(slug, n)`.
///
/// Walks every commit reachable from HEAD through ALL parents (the close
/// commit lives on the topic branch, which the PI branch reaches only as
/// the second parent of the merge-back commit) and returns the first
/// whose subject equals the subject `finish-cycle` writes AND whose tree
/// contains `handoff_rel` — the second condition keeps a hand-written
/// commit with a look-alike subject from vouching for a cycle.
///
/// `handoff_rel` is the repo-relative HANDOFF.md path (see
/// [`cycle_rel_path`]); the leaf spec's `(repo, slug, n)` signature has
/// no way to express a project that does not sit at the repo root.
///
/// Returns `None` when HEAD is unborn or no commit matches.
#[must_use]
pub fn find_close_commit(repo: &Repository, slug: &str, n: u32, handoff_rel: &Path) -> Option<Oid> {
    // Must stay equal to the subject built in `finish_cycle::commit_close_cycle`.
    let want = format_message(CommitType::Chore, slug, &format!("close {}", cycle_dir_name(n)));
    let mut walk = repo.revwalk().ok()?;
    walk.push_head().ok()?;
    for oid in walk.flatten() {
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        if commit.summary() != Some(want.as_str()) {
            continue;
        }
        if commit
            .tree()
            .is_ok_and(|tree| tree.get_path(handoff_rel).is_ok())
        {
            return Some(oid);
        }
    }
    None
}

/// Classify cycle `n` of `topic` as [`CycleSeal::Open`],
/// [`CycleSeal::Finalized`] or [`CycleSeal::CommittedUnsealed`].
///
/// `Finalized` iff the `cycle/<slug>/<NNN>` tag exists, OR HANDOFF.md and
/// ARTIFACTS.md for the cycle are in HEAD's tree AND (the close commit is
/// found by [`find_close_commit`] OR the `refs/umbod/cycle-hashes/...`
/// ref exists). Files in HEAD with neither signal are
/// `CommittedUnsealed`; everything else, including an unborn HEAD, is
/// `Open`. The hash ref is local-only, so it only ever supports the
/// verdict and is never required.
///
/// # Errors
///
/// - [`CyclesError::GitOps`] for libgit2 failures, and when the topic
///   root cannot be placed under the repository workdir (the seal is
///   undecidable then, and callers must not treat that as `Open`).
pub fn cycle_seal(topic: &Topic, repo: &Repository, n: u32) -> CyclesResult<CycleSeal> {
    let tag_ref = format!("refs/tags/{}", cycle_tag_name(&topic.slug, n));
    match repo.find_reference(&tag_ref) {
        Ok(r) => {
            return Ok(CycleSeal::Finalized {
                tagged: true,
                close_commit: r.peel_to_commit().ok().map(|c| c.id()),
            });
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        Err(e) => return Err(CyclesError::GitOps(e.into())),
    }

    let undecidable = || {
        CyclesError::GitOps(GitOpsError::Invalid(format!(
            "cannot place `{}` under the repository workdir; cycle-{n:03} cannot be classified",
            topic.root.display()
        )))
    };
    let handoff_rel = cycle_rel_path(topic, repo, n, "HANDOFF.md").ok_or_else(undecidable)?;
    let artifacts_rel = cycle_rel_path(topic, repo, n, "ARTIFACTS.md").ok_or_else(undecidable)?;
    if read_head_blob(repo, &handoff_rel)?.is_none()
        || read_head_blob(repo, &artifacts_rel)?.is_none()
    {
        return Ok(CycleSeal::Open);
    }

    let close_commit = find_close_commit(repo, &topic.slug, n, &handoff_rel);
    let hash_ref = repo
        .find_reference(&cycle_hash_ref_name(&topic.slug, n))
        .is_ok();
    if close_commit.is_some() || hash_ref {
        Ok(CycleSeal::Finalized {
            tagged: false,
            close_commit,
        })
    } else {
        Ok(CycleSeal::CommittedUnsealed)
    }
}

/// RAII guard releasing the per-topic cycle flock on drop.
#[derive(Debug)]
pub struct CycleLockGuard(fs::File);

impl Drop for CycleLockGuard {
    fn drop(&mut self) {
        // Ignore failure: we are already on the unwind path and the OS
        // releases the lock when the process exits anyway.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

/// Take a non-blocking exclusive `flock` on
/// `<topic.root>/.umbod/cycle.lock`, the lock `finish-cycle` holds for the
/// whole of its write/commit/tag transaction.
///
/// Every command that deletes or rewrites a cycle directory takes this
/// lock first: while `finish-cycle` is mid-flight (HANDOFF/ARTIFACTS
/// written, not yet committed) the cycle still classifies as
/// [`CycleSeal::Open`], so the seal alone cannot protect it. Same
/// sidecar-lock shape as [`crate::topics::lock_inbox`]: the lock lives on
/// a stable file under `.umbod/`, never on a file that may be replaced.
///
/// # Errors
///
/// - [`CyclesError::LockHeld`] when the lock cannot be taken immediately.
/// - [`CyclesError::Io`] when the lock file or its directory cannot be
///   created or opened.
pub fn try_lock_cycle(topic: &Topic) -> CyclesResult<CycleLockGuard> {
    use fs2::FileExt as _;

    let umbod_dir = topic.root.join(".umbod");
    fs::create_dir_all(&umbod_dir).map_err(|source| io_err(&umbod_dir, source))?;
    let path = umbod_dir.join("cycle.lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| io_err(&path, source))?;
    file.try_lock_exclusive().map_err(|source| CyclesError::LockHeld {
        path: path.display().to_string(),
        source,
    })?;
    Ok(CycleLockGuard(file))
}

/// Return the cycle number of an *open* orphan cycle, if any.
///
/// The check considers only the *latest* on-disk cycle (highest
/// numbered) and returns `Some(n)` only when [`cycle_seal`] says it is
/// [`CycleSeal::Open`]: no tag, and HANDOFF.md / ARTIFACTS.md not
/// committed (or HEAD unborn). A finished cycle whose tag is missing
/// (e.g. a clone made without tags) is NOT an orphan; see
/// [`detect_untagged_finalized_cycle`].
///
/// Returns `Ok(None)` when `cycles/` is empty or absent, or the latest
/// cycle is finalized / committed-unsealed.
///
/// # Errors
///
/// - [`CyclesError::Io`] for filesystem failures enumerating cycle dirs.
/// - [`CyclesError::GitOps`] for any libgit2 failure classifying the cycle.
pub fn detect_orphan_cycle(topic: &Topic, repo: &Repository) -> CyclesResult<Option<u32>> {
    let Some(latest_on_disk) = latest_cycle(topic)? else {
        return Ok(None);
    };
    match cycle_seal(topic, repo, latest_on_disk)? {
        CycleSeal::Open => Ok(Some(latest_on_disk)),
        // EXHAUSTIVE: a finalized or committed-unsealed cycle is never an orphan.
        CycleSeal::Finalized { .. } | CycleSeal::CommittedUnsealed => Ok(None),
    }
}

/// Return `(n, close_commit)` when the latest on-disk cycle is
/// finalized but its `cycle/<slug>/<NNN>` tag is absent.
///
/// The usual cause is a clone or fetch that did not carry tags. The
/// close commit is `None` when the verdict rests on the hash ref alone.
///
/// # Errors
///
/// Same as [`detect_orphan_cycle`].
pub fn detect_untagged_finalized_cycle(
    topic: &Topic,
    repo: &Repository,
) -> CyclesResult<Option<(u32, Option<Oid>)>> {
    let Some(latest_on_disk) = latest_cycle(topic)? else {
        return Ok(None);
    };
    match cycle_seal(topic, repo, latest_on_disk)? {
        CycleSeal::Finalized {
            tagged: false,
            close_commit,
        } => Ok(Some((latest_on_disk, close_commit))),
        // EXHAUSTIVE: tagged-finalized, open and committed-unsealed cycles
        // are not "finalized but untagged".
        CycleSeal::Finalized { tagged: true, .. } | CycleSeal::Open | CycleSeal::CommittedUnsealed => {
            Ok(None)
        }
    }
}

// ---------------------------------------------------------------------------
// Step 2: HANDOFF.md / ARTIFACTS.md / WORKLOG.md writers
// ---------------------------------------------------------------------------

/// Typed view of the YAML frontmatter at the top of `HANDOFF.md`.
///
/// Matches R01 §"finish-cycle" verbatim:
///
/// ```yaml
/// cycle: <u32>
/// topic: <slug>
/// artifacts: [paths]
/// roadmap_refs: [paths]
/// next_decision: "..."
/// outcome: open | proposed-resolution | blocked-on-questions | escalated
/// ```
///
/// `Outcome` serialises kebab-case via [`crate::cli::CycleOutcome`]'s
/// `serde(rename_all = "kebab-case")`. Field order on disk follows the
/// declaration order below; serde_yaml emits keys in struct order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffFrontmatter {
    /// Cycle number — must equal the directory's `cycle-NNN` numeric suffix.
    pub cycle: u32,
    /// Topic slug — must equal the parent topic's directory name.
    pub topic: String,
    /// Artifact paths (reports, code) produced this cycle.
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// `__roadmap__/` references for `dirtree-rdm`.
    #[serde(default)]
    pub roadmap_refs: Vec<String>,
    /// Concise next-cycle decision pointer surfaced in `umbod questions`.
    pub next_decision: String,
    /// Cycle outcome (drives the topic FSM transition).
    pub outcome: Outcome,
}

/// Library-level inputs to [`write_cycle_files`].
///
/// Parallel to the clap-derived `Command::FinishCycle` variant in
/// [`crate::cli`]; that variant carries the wire-level CLI fields (e.g.
/// `escalation_reason`, `no_tag`) that drive control flow in the
/// command handler. This struct is the *file-writing* contract — the
/// minimal data needed to produce HANDOFF / ARTIFACTS / WORKLOG. The
/// CLI handler in a later leaf will distil `Command::FinishCycle` into
/// a [`FinishCycleArgs`] and pass it here.
///
/// Borrows are `&str` / `&[String]` rather than owned values so the CLI
/// layer can pass without cloning.
#[derive(Debug, Clone, Copy)]
pub struct FinishCycleArgs<'a> {
    /// `next_decision` text recorded verbatim in HANDOFF.
    pub next_decision: &'a str,
    /// Artifact paths (relative to the project root, by convention).
    pub artifacts: &'a [String],
    /// `__roadmap__/` references touched this cycle.
    pub roadmap_refs: &'a [String],
    /// Cycle outcome — drives the FSM and is recorded in HANDOFF.
    pub outcome: Outcome,
}

/// Validate fields independently of disk context.
fn validate_handoff_fields(fm: &HandoffFrontmatter) -> std::result::Result<(), String> {
    if fm.topic.is_empty() {
        return Err("`topic` must not be empty".to_owned());
    }
    if fm.topic.chars().any(char::is_whitespace) {
        return Err("`topic` must not contain whitespace".to_owned());
    }
    if fm.next_decision.trim().is_empty() {
        return Err("`next_decision` must not be empty".to_owned());
    }
    Ok(())
}

/// Write the three per-cycle files atomically and chmod them read-only.
///
/// Sequence:
/// 1. Build [`HandoffFrontmatter`] from `args` and validate it.
/// 2. Render HANDOFF.md = `--- yaml ---` + a brief outcome-summary body.
/// 3. Render ARTIFACTS.md = a stable bullet list of artifact paths and
///    roadmap refs (consumed by `umbod log` and `umbod search-reports`).
/// 4. Verify `<cycle_dir>/WORKLOG.md` already exists (written in place by
///    `umbod begin-cycle`) and seal it read-only — its bytes are not
///    re-read or overwritten.
/// 5. After every successful write, set the file to read-only
///    (`0o444` on Unix, `set_readonly(true)` on Windows). The chmod is
///    advisory — the immutability hash in Step 3 is the load-bearing
///    guard. Failures here are surfaced as I/O errors so the caller
///    knows the immutability hint did not stick.
///
/// `<cycle_dir>` must already exist (call [`create_cycle_dir`] first
/// during begin-cycle). This function does not create it; that
/// separation matches the begin-cycle / finish-cycle split in the
/// protocol.
///
/// # Errors
///
/// - [`CyclesError::InvalidHandoff`] when the frontmatter fails
///   validation.
/// - [`CyclesError::Yaml`] when serde_yaml refuses to serialise the
///   frontmatter (essentially impossible for the closed schema).
/// - [`CyclesError::Io`] for any I/O failure: missing cycle dir,
///   missing WORKLOG.md, write failure, chmod failure.
///
/// # Memory
///
/// The HANDOFF and ARTIFACTS files are produced by string concatenation
/// in-memory. WORKLOG.md is sealed in place and never read into memory
/// by this function.
pub fn write_cycle_files(
    topic: &Topic,
    n: u32,
    args: FinishCycleArgs<'_>,
) -> CyclesResult<()> {
    let cycle_dir = cycle_dir_path(topic, n);
    if !cycle_dir.is_dir() {
        return Err(io_err(
            &cycle_dir,
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "cycle directory must exist before writing HANDOFF/ARTIFACTS/WORKLOG",
            ),
        ));
    }

    let fm = HandoffFrontmatter {
        cycle: n,
        topic: topic.slug.clone(),
        artifacts: args.artifacts.to_vec(),
        roadmap_refs: args.roadmap_refs.to_vec(),
        next_decision: args.next_decision.to_owned(),
        outcome: args.outcome,
    };
    validate_handoff_fields(&fm).map_err(|message| CyclesError::InvalidHandoff {
        path: cycle_dir.join("HANDOFF.md").display().to_string(),
        message,
    })?;

    // --- HANDOFF.md ---------------------------------------------------------
    let yaml = serde_yaml::to_string(&fm).map_err(|source| CyclesError::Yaml {
        path: cycle_dir.join("HANDOFF.md").display().to_string(),
        source,
    })?;
    let yaml_trimmed = yaml.trim_end_matches('\n');
    let body = render_handoff_body(&fm);
    let mut handoff = String::with_capacity(yaml_trimmed.len() + body.len() + 16);
    handoff.push_str("---\n");
    handoff.push_str(yaml_trimmed);
    handoff.push_str("\n---\n");
    handoff.push_str(&body);
    let handoff_path = cycle_dir.join("HANDOFF.md");
    write_then_readonly(&handoff_path, handoff.as_bytes())?;

    // --- ARTIFACTS.md -------------------------------------------------------
    let artifacts_md = render_artifacts(&fm);
    let artifacts_path = cycle_dir.join("ARTIFACTS.md");
    write_then_readonly(&artifacts_path, artifacts_md.as_bytes())?;

    // --- WORKLOG.md ---------------------------------------------------------
    // WORKLOG.md is no longer copied in from an external source path: since
    // `umbod begin-cycle` writes+commits a writable in-place WORKLOG.md
    // template for every fresh cycle, the file is already present on disk
    // by the time `finish-cycle` runs. We seal it as-is — verify it exists,
    // then chmod it read-only — without re-reading or overwriting its
    // bytes, so whatever the LLM authored in place is what ships.
    let worklog_path = cycle_dir.join("WORKLOG.md");
    if !worklog_path.is_file() {
        return Err(io_err(
            &worklog_path,
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "WORKLOG.md must already exist in the cycle dir (written by begin-cycle) before finish-cycle can seal it",
            ),
        ));
    }
    set_readonly(&worklog_path)?;

    Ok(())
}

/// Render a brief HANDOFF.md body summarising the outcome. Kept
/// deliberately minimal; the YAML frontmatter is the structured record.
fn render_handoff_body(fm: &HandoffFrontmatter) -> String {
    let outcome_label = match fm.outcome {
        Outcome::Open => "open",
        Outcome::ProposedResolution => "proposed-resolution",
        Outcome::BlockedOnQuestions => "blocked-on-questions",
        Outcome::Escalated => "escalated",
    };
    format!(
        "# Cycle {cycle:03} HANDOFF\n\nOutcome: **{outcome_label}**\n\nNext decision: {next}\n",
        cycle = fm.cycle,
        next = fm.next_decision,
    )
}

/// Render ARTIFACTS.md from the frontmatter's `artifacts` and
/// `roadmap_refs` lists. Empty sections collapse to a single
/// "(none)" placeholder so downstream `umbod log` always sees a
/// well-formed structure.
fn render_artifacts(fm: &HandoffFrontmatter) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Cycle {n:03} ARTIFACTS\n\n", n = fm.cycle));
    out.push_str("## Artifacts\n\n");
    if fm.artifacts.is_empty() {
        out.push_str("(none)\n");
    } else {
        for path in &fm.artifacts {
            out.push_str(&format!("- {path}\n"));
        }
    }
    out.push_str("\n## Roadmap refs\n\n");
    if fm.roadmap_refs.is_empty() {
        out.push_str("(none)\n");
    } else {
        for path in &fm.roadmap_refs {
            out.push_str(&format!("- {path}\n"));
        }
    }
    out
}

/// Write `bytes` to `path` (overwriting), then mark the file read-only.
fn write_then_readonly(path: &Path, bytes: &[u8]) -> CyclesResult<()> {
    fs::write(path, bytes).map_err(|source| io_err(path, source))?;
    set_readonly(path)?;
    Ok(())
}

#[cfg(unix)]
fn set_readonly(path: &Path) -> CyclesResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut perms = fs::metadata(path)
        .map_err(|source| io_err(path, source))?
        .permissions();
    // CAST: 0o444 is a fixed POSIX file-mode constant (r--r--r--); not
    // arithmetic, so no truncation/lossless concerns.
    perms.set_mode(0o444);
    fs::set_permissions(path, perms).map_err(|source| io_err(path, source))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_readonly(path: &Path) -> CyclesResult<()> {
    let mut perms = fs::metadata(path)
        .map_err(|source| io_err(path, source))?
        .permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms).map_err(|source| io_err(path, source))?;
    Ok(())
}

/// Re-parse `path` as a HANDOFF.md frame (`---\n<yaml>\n---\n<body>`)
/// and return the typed frontmatter on success.
///
/// Used by `umbod log` to surface a HANDOFF without duplicating the
/// frame parser, and by tests to round-trip the writer.
///
/// # Errors
///
/// - [`CyclesError::Io`] if the file cannot be read.
/// - [`CyclesError::InvalidHandoff`] if the file lacks a leading
///   `---` fence, has no closing fence, or fails schema validation.
/// - [`CyclesError::Yaml`] if `serde_yaml` rejects the YAML block.
///
/// # Memory
///
/// Reads the entire file into memory. HANDOFF files are bounded by
/// editor-friendly sizes (few KiB); streaming parse is unnecessary.
pub fn validate_handoff(path: &Path) -> CyclesResult<HandoffFrontmatter> {
    let raw = fs::read_to_string(path).map_err(|source| io_err(path, source))?;
    let after_open = raw
        .strip_prefix("---\n")
        .or_else(|| raw.strip_prefix("---\r\n"))
        .ok_or_else(|| CyclesError::InvalidHandoff {
            path: path.display().to_string(),
            message: "missing YAML frontmatter: expected leading `---` fence".to_owned(),
        })?;
    let close_idx = find_closing_fence(after_open).ok_or_else(|| CyclesError::InvalidHandoff {
        path: path.display().to_string(),
        message: "unterminated YAML frontmatter: closing `---` fence not found".to_owned(),
    })?;
    // BORROW: yaml_src is a borrowed slice into `raw`; serde_yaml owns
    // any allocations it produces from it.
    let yaml_src = &after_open[..close_idx];
    let fm: HandoffFrontmatter = serde_yaml::from_str(yaml_src).map_err(|source| CyclesError::Yaml {
        path: path.display().to_string(),
        source,
    })?;
    validate_handoff_fields(&fm).map_err(|message| CyclesError::InvalidHandoff {
        path: path.display().to_string(),
        message,
    })?;
    Ok(fm)
}

/// Locate the next line consisting solely of `---` (LF or CRLF). Mirrors
/// `state::find_closing_fence` so HANDOFF and STATUS share frame semantics.
fn find_closing_fence(s: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in s.split_inclusive('\n') {
        let trimmed = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
        if trimmed == "---" {
            return Some(offset);
        }
        offset += line.len();
    }
    let tail = &s[offset..];
    if tail == "---" {
        return Some(offset);
    }
    None
}

// ---------------------------------------------------------------------------
// Step 3: Cycle directory immutability hash
// ---------------------------------------------------------------------------

/// Fixed read order for [`compute_cycle_dir_hash`]. Reordering this list
/// changes every existing cycle-dir hash and is therefore a
/// protocol-visible change — keep this constant in sync with R01
/// §"Cycle dir immutability".
pub const CYCLE_FILES: [&str; 3] = ["HANDOFF.md", "ARTIFACTS.md", "WORKLOG.md"];

/// Filenames `finish-cycle` itself synthesizes fresh into the cycle dir
/// on every run — as opposed to `WORKLOG.md`, which the agent authors
/// in place over the course of the cycle and `write_cycle_files` only
/// seals (never rewrites).
///
/// Single source of truth for
/// [`crate::commands::llm::finish_cycle::pre_tag_orphan_engaged`] and
/// [`crate::commands::llm::finish_cycle::reclaim_pre_tag_orphan`]: a
/// pre-tag orphan's `HANDOFF.md` / `ARTIFACTS.md` are always safe to
/// unlink and regenerate (they hold nothing the agent could not
/// reproduce by re-running finish-cycle), but `WORKLOG.md` is handled
/// separately by those callers and is never deleted or restored.
pub const FINISH_SYNTHESIZED_FILES: [&str; 2] = ["HANDOFF.md", "ARTIFACTS.md"];

/// Compute the SHA-256 hash of the three per-cycle files in `cycle_dir`.
///
/// Reads `HANDOFF.md`, `ARTIFACTS.md`, `WORKLOG.md` from `cycle_dir` in
/// the fixed order given by [`CYCLE_FILES`], frames each as
/// `<filename>:<bytes>\0` (mirrors [`crate::state::pi_files_hash`]),
/// and returns the SHA-256 digest of the concatenation. The framing
/// guards against boundary-injection rewrites: appending one file's
/// contents to another and renaming cannot produce a colliding hash.
///
/// Missing files are treated as empty (consistent with `pi_files_hash`),
/// but in practice all three files are present after a successful
/// `finish-cycle` — a missing file already signals drift and the hash
/// will still mismatch the stored value.
///
/// # Errors
///
/// Returns [`CyclesError::Io`] for any non-`NotFound` read failure.
///
/// # Memory
///
/// Reads each file fully into memory before hashing. The three cycle
/// files are bounded by editor-friendly sizes (HANDOFF + ARTIFACTS
/// rarely > 10 KiB; WORKLOG is the dominant term and rarely > 100 KiB).
pub fn compute_cycle_dir_hash(cycle_dir: &Path) -> CyclesResult<[u8; 32]> {
    use sha2::{Digest as _, Sha256};
    let mut hasher = Sha256::new();
    for name in CYCLE_FILES {
        let path = cycle_dir.join(name);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(io_err(&path, e)),
        };
        hasher.update(name.as_bytes());
        hasher.update(b":");
        hasher.update(&bytes);
        hasher.update(b"\0");
    }
    let out = hasher.finalize();
    let mut hash = [0u8; 32];
    // INDEX: copy the 32-byte SHA-256 digest into a fixed-size array. The
    // `Sha256` output is statically `GenericArray<u8, U32>`, so the slice
    // copy is bounds-safe by construction.
    hash.copy_from_slice(&out);
    Ok(hash)
}

/// Format a 32-byte digest as a 64-char lowercase hex string.
fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Parse a 64-char lowercase-hex string into a 32-byte digest.
fn hex_to_digest(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        // BORROW: `chunk` is a 2-byte slice of `s`'s bytes; we only read
        // it for the parse and never retain the borrow.
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        // INDEX: `i` ranges from 0..32 because `chunks(2)` over a 64-byte
        // string yields exactly 32 chunks; bounds-safe by construction.
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Reference name for the immutability hash of `(slug, cycle)`.
///
/// Format: `refs/umbod/cycle-hashes/<slug>/<NNN>` with three-digit
/// zero-pad. Lives under `refs/umbod/` so it is invisible to `git
/// log` / `git branch` / `git tag`, like the snapshot refs.
#[must_use]
pub fn cycle_hash_ref_name(slug: &str, cycle: u32) -> String {
    format!("refs/umbod/cycle-hashes/{slug}/{cycle:03}")
}

/// Persist the cycle's immutability hash by force-updating
/// `refs/umbod/cycle-hashes/<slug>/<NNN>` to a tree-only commit whose
/// message body is the lowercase-hex digest.
///
/// The commit has no parent and an empty tree — its sole purpose is to
/// anchor the digest under a ref. This mirrors
/// [`crate::git_ops::write_pi_snapshot`]'s tree-only-commit idiom so the
/// two ref namespaces share storage shape.
///
/// `sig` is used as both author and committer on the hash commit.
/// Callers resolve this once — typically via
/// [`crate::identity::agent_signature`] — and pass a shared borrow.
///
/// # Errors
///
/// - [`CyclesError::GitOps`] for any libgit2 failure (commit creation,
///   ref update).
pub fn store_cycle_hash(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    hash: &[u8; 32],
    sig: &git2::Signature<'_>,
) -> CyclesResult<()> {
    let treebuilder = repo
        .treebuilder(None)
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    let tree_oid = treebuilder.write().map_err(|e| CyclesError::GitOps(e.into()))?;
    let tree = repo.find_tree(tree_oid).map_err(|e| CyclesError::GitOps(e.into()))?;

    let hex = hex_lower(hash);
    let message = format!("umbod cycle-hash: topic={slug} cycle={cycle:03}\n\n{hex}\n");
    let commit_oid = repo
        .commit(None, sig, sig, &message, &tree, &[])
        .map_err(|e| CyclesError::GitOps(e.into()))?;

    let ref_name = cycle_hash_ref_name(slug, cycle);
    repo.reference(&ref_name, commit_oid, true, "umbod: store_cycle_hash")
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    Ok(())
}

/// Persist the cycle hash using a synthetic umbod identity.
///
/// Back-compat shim for tests: delegates to [`store_cycle_hash`] with
/// a `Signature::now("umbod", "umbod@invalid.local")` so the many existing
/// test call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`store_cycle_hash`] plus a [`CyclesError::GitOps`]
/// failure if the fallback signature cannot be built.
#[allow(dead_code)]
pub fn store_cycle_hash_compat(
    repo: &Repository,
    slug: &str,
    cycle: u32,
    hash: &[u8; 32],
) -> CyclesResult<()> {
    let sig = git2::Signature::now("umbod", "umbod@invalid.local")
        .map_err(|e| CyclesError::GitOps(e.into()))?;
    store_cycle_hash(repo, slug, cycle, hash, &sig)
}

/// Load the previously-stored hash for `(slug, cycle)`.
///
/// Returns `None` if the ref does not exist (no prior `store_cycle_hash`
/// call for this cycle).
///
/// # Errors
///
/// - [`CyclesError::GitOps`] for any libgit2 failure peeling the ref to
///   a commit.
/// - [`CyclesError::ImmutabilityDrift`] when the commit message exists
///   but does not contain a 64-char lowercase-hex digest line — this
///   signals foreign-tool tampering with the ref namespace.
pub fn load_cycle_hash(
    repo: &Repository,
    slug: &str,
    cycle: u32,
) -> CyclesResult<Option<[u8; 32]>> {
    let ref_name = cycle_hash_ref_name(slug, cycle);
    let r = match repo.find_reference(&ref_name) {
        Ok(r) => r,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(CyclesError::GitOps(e.into())),
    };
    let commit = r.peel_to_commit().map_err(|e| CyclesError::GitOps(e.into()))?;
    let msg = commit.message().unwrap_or("");
    // Find the first line that is exactly 64 lowercase-hex characters.
    let digest = msg.lines().find_map(|l| hex_to_digest(l.trim()));
    match digest {
        Some(d) => Ok(Some(d)),
        None => Err(CyclesError::ImmutabilityDrift {
            path: ref_name.clone(),
            message: format!(
                "cycle-hash ref `{ref_name}` does not contain a 64-char hex digest"
            ),
        }),
    }
}

/// Recompute the cycle-dir hash and compare it to the stored value.
///
/// Returns `Ok(())` only when the ref exists and the stored digest
/// matches the freshly-computed one byte-for-byte. A missing ref is
/// surfaced as [`CyclesError::ImmutabilityDrift`] (an unfinalized cycle
/// has no immutability claim to violate, but callers should never
/// invoke `check_cycle_immutability` on one); a digest mismatch is the
/// drift case proper.
///
/// # Errors
///
/// - [`CyclesError::ImmutabilityDrift`] when either the ref is missing
///   or the recomputed hash differs from the stored hash. The error
///   message includes both digests so the PI can grep an audit log.
/// - [`CyclesError::Io`] / [`CyclesError::GitOps`] propagated from
///   [`compute_cycle_dir_hash`] / [`load_cycle_hash`].
pub fn check_cycle_immutability(
    topic: &Topic,
    repo: &Repository,
    n: u32,
) -> CyclesResult<()> {
    let cycle_dir = cycle_dir_path(topic, n);
    let computed = compute_cycle_dir_hash(&cycle_dir)?;
    let stored = load_cycle_hash(repo, &topic.slug, n)?.ok_or_else(|| {
        CyclesError::ImmutabilityDrift {
            path: cycle_dir.display().to_string(),
            message: format!(
                "no stored hash for `{slug}/{n:03}`; cycle was never finalized",
                slug = topic.slug,
            ),
        }
    })?;
    if computed == stored {
        Ok(())
    } else {
        Err(CyclesError::ImmutabilityDrift {
            path: cycle_dir.display().to_string(),
            message: format!(
                "cycle-dir hash drifted: stored={stored_hex}, computed={computed_hex}",
                stored_hex = hex_lower(&stored),
                computed_hex = hex_lower(&computed),
            ),
        })
    }
}

#[cfg(test)]
mod worklog_template_tests {
    use super::{render_worklog_template, worklog_is_unauthored};

    #[test]
    fn render_worklog_template_substitutes_slug_and_cycle() {
        let rendered = render_worklog_template("finish-cycle-worklog", 7);
        assert!(
            rendered.contains("finish-cycle-worklog"),
            "rendered template missing slug: {rendered}"
        );
        assert!(
            rendered.contains("cycle-007"),
            "rendered template missing zero-padded cycle: {rendered}"
        );
        assert!(!rendered.contains("{{slug}}"));
        assert!(!rendered.contains("{{cycle}}"));
    }

    #[test]
    fn worklog_is_unauthored_true_for_template_and_empty() {
        let rendered = render_worklog_template("some-topic", 0);
        assert!(worklog_is_unauthored(
            rendered.as_bytes(),
            "some-topic",
            0
        ));
        assert!(worklog_is_unauthored(b"", "some-topic", 0));
        assert!(worklog_is_unauthored(b"   \n\t\n", "some-topic", 0));
    }

    #[test]
    fn worklog_is_unauthored_false_after_edit() {
        let mut rendered = render_worklog_template("some-topic", 0).into_bytes();
        rendered.push(b'x');
        assert!(!worklog_is_unauthored(&rendered, "some-topic", 0));
    }
}

