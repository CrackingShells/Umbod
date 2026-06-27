//! `umbod inbox-ack <topic> --items i1,i2,...` — two-phase consumption
//! of `INBOX.md` entries with an audit trail.
//!
//! Step 2 of the cmd-llm-signaling leaf.
//!
//! ## Identifier scheme
//!
//! Each `items[i]` is the lowercase 64-char SHA-256 hex digest of an
//! `INBOX.md` entry's *normalized text*. Normalization strips leading
//! and trailing whitespace from the entry block — so a writer's
//! cosmetic `\n\n` separator does not change the digest. The LLM's
//! companion read path (a future `umbod inbox-list`-style command)
//! produces the same digests over the same entries; this handler is
//! the consumer that the LLM hands the digests back to.
//!
//! Hashing the *normalized* text (rather than just the raw block bytes)
//! tolerates harmless reflow — appenders may add trailing newlines, the
//! file may have a leading blank line, etc. — without changing the
//! identifier the LLM saw.
//!
//! Entries are split on runs of one-or-more blank lines (`\n\n+`),
//! matching the shape that [`crate::topics::append_inbox`] produces.
//! Empty / whitespace-only chunks are dropped.
//!
//! ## Cycle dir target
//!
//! Archive lives at `<topic_root>/cycles/cycle-NNN/INBOX-consumed.md`
//! where `NNN = latest_cycle(topic)`. The expected flow is *mid-cycle*:
//! `begin-cycle` has already created `cycle-NNN/`, the LLM consumes
//! INBOX entries, and this handler archives them under that cycle's
//! audit trail.
//!
//! Defensive case — no cycle on disk yet: archive into
//! `cycles/cycle-NNN/` where `NNN = next_cycle_number(topic)` (the
//! slot that the upcoming `begin-cycle` will create). The handler
//! creates the directory if missing so the archive write does not
//! depend on `begin-cycle` having run. This keeps the audit trail
//! intact even on a pre-cycle ack — at worst it occupies the
//! soon-to-be-created cycle dir; the upcoming `begin-cycle` is a no-op
//! on the consumed file.
//!
//! Multi-pass acks within one cycle append to the same file (open with
//! `create | append`); this lets the LLM consume INBOX in batches
//! across the same cycle without overwriting earlier batches' record.
//!
//! ## Concurrency
//!
//! Acquires an exclusive `flock` on `INBOX.md` for the entire ack:
//! read → verify → archive → truncate-and-rewrite → release. A
//! concurrent [`crate::topics::append_inbox`] blocks on the same
//! `flock`; once we release, the appender writes its entry to the
//! filtered INBOX (which now contains only the kept entries plus,
//! shortly, the new one). Hashes the appender produced before
//! blocking remain valid against the *new* INBOX because we never
//! touched the kept entries' bytes.
//!
//! ## Audit-trail commit
//!
//! After the flock-protected ack completes with `acked > 0`, the
//! handler opens the project repository and creates a single
//! `chore(<slug>): consume <N> inbox item(s) for cycle-NNN` commit via
//! libgit2. The commit's tree is built by overlaying just the two
//! changed paths (`__threads__/<slug>/INBOX.md` and
//! `__threads__/<slug>/cycles/cycle-NNN/INBOX-consumed.md`) on top of
//! HEAD's tree via a scratch `git2::Index`, mirroring the
//! `commands/pi/ack.rs` selective-stage pattern. libgit2 commits do
//! not run hooks, consistent with `init` / `pi-ack`. After the commit
//! lands, the on-disk index is refreshed for the two paths so a
//! subsequent `umbod` command in the same process does not see them as
//! `INDEX_DELETED` against the new HEAD tree.
//!
//! When `project_root` is not a git repository (the legacy
//! synthetic-topic test path) the commit step is skipped silently —
//! the filesystem state is sufficient to drive the auto-flip
//! predicate. When `acked == 0` the commit step is also skipped (no
//! audit-trail change to record).

use std::collections::HashSet;
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use anyhow::{anyhow, Context as _, Result};
use git2::Repository;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::cli::OutputMode;
use crate::commits::{format_message, CommitType};
use crate::cycles::{cycle_dir_path, latest_cycle, next_cycle_number};
use crate::identity::AuthorOverride;
use crate::topics::{enumerate_topics, Topic};
use crate::ux::color::ColorConfig;
use crate::ux::json::{render_summary, SummaryArgs};

/// JSON output schema for `umbod inbox-ack`.
///
/// Mirrors the leaf spec's summary: number of entries acked plus the
/// archive path so downstream tooling can locate the audit trail.
#[derive(Debug, Clone, Serialize)]
pub struct InboxAckOutput {
    /// Topic slug.
    pub topic: String,
    /// Number of entries successfully acked.
    pub acked: usize,
    /// Cycle number that received the archive (the cycle whose
    /// `INBOX-consumed.md` was created or appended).
    pub cycle: u32,
    /// Absolute path to `cycles/cycle-NNN/INBOX-consumed.md`.
    pub archive_path: String,
    /// Hex SHA of the audit-trail commit, when one was created.
    /// `None` when `acked == 0` (no-op short-circuit) or when
    /// `project_root` is not a git repository (the legacy
    /// synthetic-topic test path).
    pub commit: Option<String>,
    /// Project-root-relative paths committed by the audit-trail commit,
    /// in canonical (INBOX.md, INBOX-consumed.md) order. Empty when
    /// `commit` is `None`.
    pub commit_files: Vec<String>,
}

/// Run the `umbod inbox-ack` command end-to-end (no author override).
///
/// Back-compat shim for tests: delegates to [`run_inbox_ack_as`] with
/// `author = None` so existing test call sites stay unchanged.
///
/// # Errors
///
/// Propagates any error from [`run_inbox_ack_as`].
#[allow(dead_code)]
pub fn run_inbox_ack(
    topic: &str,
    items: &[String],
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    run_inbox_ack_as(topic, items, project_root, None, mode, color)
}

/// Run the `umbod inbox-ack` command end-to-end with an optional author
/// override.
///
/// `project_root` is the project / worktree root; tests bypass the
/// cwd resolver in [`crate::commands::llm::inbox_ack`] and pass an
/// explicit `tempfile::tempdir()` path here.
///
/// `items` is the list of stable per-entry identifiers (lowercase
/// 64-char SHA-256 hex digests of normalized entry text). Empty
/// `items` is treated as a no-op — the handler returns success
/// without touching the filesystem.
///
/// `author` overrides the audit-trail commit author. When `None`, the
/// identity is resolved from `umbod.agent.*` git config, falling back
/// to the synthetic umbod identity.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when:
/// - topic enumeration fails (e.g. `__threads__/` missing or a sibling
///   `STATUS.md` is malformed);
/// - `topic` does not match any enumerated slug;
/// - `INBOX.md` cannot be opened, locked, read, or rewritten;
/// - any element of `items` does not match the normalized digest of a
///   current INBOX entry — the handler refuses with a structured
///   message naming the unmatched ids and INBOX is left untouched;
/// - the archive write (`cycles/cycle-NNN/INBOX-consumed.md`) fails;
/// - the audit-trail commit step fails (`project_root` is a git
///   repository but any of: scratch-index seed from HEAD, `repo.blob`
///   write, scratch-tree write, signature build, `repo.commit`, or the
///   post-commit on-disk index refresh);
/// - JSON serialization fails when `json` is `true` (essentially
///   impossible for the closed schema).
pub fn run_inbox_ack_as(
    topic: &str,
    items: &[String],
    project_root: &Path,
    author: Option<&AuthorOverride>,
    mode: OutputMode,
    color: &ColorConfig,
) -> Result<()> {
    let topics = enumerate_topics(project_root).with_context(|| {
        format!(
            "failed to enumerate topics under `{}`",
            project_root.display()
        )
    })?;
    let resolved = find_topic(&topics, topic)?;

    // Resolve the archive cycle dir BEFORE acquiring the flock so we
    // do not hold the lock across cycles dir creation. The cycle
    // number is monotone — once chosen, the directory is stable for
    // the duration of the ack.
    let (cycle_n, archive_path) = resolve_archive_target(resolved)
        .with_context(|| format!("failed to resolve archive cycle dir for topic `{topic}`"))?;

    let acked = ack_under_lock(resolved, items, &archive_path)
        .with_context(|| format!("failed to ack INBOX entries for topic `{topic}`"))?;

    // Audit-trail commit: only when something actually changed AND the
    // project_root is a real git repo. The commit step is opportunistic
    // — legacy synthetic-topic tests pass a plain `tempdir()` with no
    // `.git/` and rely on the filesystem state alone.
    let (commit_sha, commit_files) = if acked > 0 {
        match Repository::open(project_root) {
            Ok(repo) => commit_inbox_ack(&repo, resolved, cycle_n, acked, author)
                .with_context(|| format!("failed to commit inbox-ack for topic `{topic}`"))?,
            Err(_) => (None, Vec::new()),
        }
    } else {
        (None, Vec::new())
    };

    let output = InboxAckOutput {
        topic: resolved.slug.clone(),
        acked,
        cycle: cycle_n,
        archive_path: archive_path.display().to_string(),
        commit: commit_sha,
        commit_files,
    };

    if matches!(mode, OutputMode::Json) {
        let s = serde_json::to_string(&output)
            .context("failed to serialize inbox-ack output as JSON")?;
        println!("{s}");
    } else {
        let verb_object = format!("inbox-ack topic {topic}");
        let commit_suffix = match output.commit.as_deref() {
            // INDEX: short SHA is the first 7 hex chars; libgit2 OIDs
            // are always 40 chars long, so this slice is bounds-safe.
            Some(sha) => format!(" [commit {short}]", short = &sha[..7]),
            None => String::new(),
        };
        let details_human = format!(
            "{acked} entr{plural} archived to `{path}` (cycle-{cycle:03}).{commit_suffix}",
            acked = output.acked,
            plural = if output.acked == 1 { "y" } else { "ies" },
            path = output.archive_path,
            cycle = output.cycle,
        );
        println!(
            "{}",
            render_summary(SummaryArgs {
                command: "inbox-ack",
                topic: Some(topic),
                verb_object: &verb_object,
                details_human: &details_human,
                details_json: serde_json::Value::Null,
                mode,
                color,
                transition: None,
            }),
        );
    }
    Ok(())
}

/// Compute the lowercase 64-char SHA-256 hex digest of `text`.
///
/// Public so a future LLM-facing `umbod inbox-list` (or equivalent)
/// can produce the same digests this handler verifies against.
#[must_use]
pub fn entry_digest(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let out = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in out.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// JSON-serialisable view of one INBOX entry, exposed by `umbod wake`
/// and `umbod show` so the LLM (or PI) can pass the `id` straight back
/// to `umbod inbox-ack --items <id>` without re-deriving the digest.
///
/// `id` is the lowercase 64-char SHA-256 hex computed by
/// [`entry_digest`] over the *normalized* (trimmed) entry text — the
/// exact same value that `inbox-ack` verifies against. `preview` is a
/// short, single-line excerpt suitable for human display; `full_text`
/// preserves the verbatim normalized entry so consumers can render the
/// whole block without re-reading INBOX.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InboxEntryView {
    /// Lowercase 64-char SHA-256 hex digest of the entry's normalized
    /// (trimmed) text. Pass this verbatim to
    /// `umbod inbox-ack --items <id>`.
    pub id: String,
    /// Single-line preview of the entry (first ~60 chars; embedded
    /// newlines collapsed to a space). Intended for human-readable
    /// listings; not for hashing.
    pub preview: String,
    /// The full normalized entry text (leading/trailing whitespace
    /// stripped, internal newlines preserved). Hashing this string
    /// reproduces `id`.
    pub full_text: String,
}

/// Build the [`InboxEntryView`] list for `inbox` content, reusing
/// [`split_entries`] + [`entry_digest`] so `umbod wake` and
/// `umbod show` surface ids that are byte-equal to what `inbox-ack`
/// will accept.
///
/// This is the single source of truth that prevents drift between the
/// id-producing surfaces (`wake`/`show`) and the id-consuming surface
/// (`inbox-ack`): all three call [`split_entries`] then
/// [`entry_digest`] over the same normalized entry strings.
#[must_use]
pub fn build_inbox_entry_views(inbox: &str) -> Vec<InboxEntryView> {
    let entries = split_entries(inbox);
    let mut out: Vec<InboxEntryView> = Vec::with_capacity(entries.len());
    for entry in entries {
        let id = entry_digest(&entry);
        let preview = entry_preview(&entry);
        out.push(InboxEntryView {
            id,
            preview,
            full_text: entry,
        });
    }
    out
}

/// Length cap (in chars, not bytes) for the single-line preview text
/// surfaced by [`InboxEntryView::preview`].
const INBOX_PREVIEW_MAX_CHARS: usize = 60;

/// Build a single-line preview of `entry` capped at
/// [`INBOX_PREVIEW_MAX_CHARS`]. Embedded newlines collapse to a
/// single space; trailing whitespace is trimmed; an ellipsis (`…`)
/// is appended when the entry was truncated.
fn entry_preview(entry: &str) -> String {
    // EXPLICIT: collapse every run of whitespace (including embedded
    // `\n`) to a single space so the preview is always one line.
    let mut collapsed = String::with_capacity(entry.len().min(INBOX_PREVIEW_MAX_CHARS * 2));
    let mut last_was_space = false;
    for ch in entry.chars() {
        if ch.is_whitespace() {
            if !last_was_space && !collapsed.is_empty() {
                collapsed.push(' ');
            }
            last_was_space = true;
        } else {
            collapsed.push(ch);
            last_was_space = false;
        }
    }
    let trimmed = collapsed.trim_end();
    // EXPLICIT: count chars (not bytes) so multibyte UTF-8 entries do
    // not break the truncation cap on a non-char-boundary slice.
    let char_count = trimmed.chars().count();
    if char_count <= INBOX_PREVIEW_MAX_CHARS {
        return trimmed.to_owned();
    }
    let mut out = String::with_capacity(INBOX_PREVIEW_MAX_CHARS * 2 + 4);
    for (i, ch) in trimmed.chars().enumerate() {
        if i >= INBOX_PREVIEW_MAX_CHARS {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// Short-form (7-hex-char) display id for human-mode listings, mirroring
/// the `git log --oneline` short-sha convention. Pairs with the full
/// 64-char `id` surfaced in JSON.
///
/// [`entry_digest`] always returns a 64-char ASCII hex string, so the
/// 7-char prefix is always on a valid char boundary. Defensive fallback
/// returns the input unchanged when the digest is shorter than 7 chars
/// (cannot happen for `entry_digest`-produced ids).
#[must_use]
pub fn short_entry_id(id: &str) -> &str {
    // INDEX: `entry_digest` produces lowercase ASCII hex; every byte is
    // also a char, so `id.get(..7)` is bounds-safe for the contract.
    id.get(..7).unwrap_or(id)
}

/// Split `inbox` content into entry blocks separated by one-or-more
/// blank lines (matching the shape produced by
/// [`crate::topics::append_inbox`]). Returns the list of normalized
/// (trimmed) entry strings; empty / whitespace-only chunks are
/// dropped.
///
/// Each returned entry preserves *internal* newlines so multi-line
/// entries (e.g. timestamp + body) hash to a stable digest. Only
/// leading and trailing whitespace are stripped.
#[must_use]
pub fn split_entries(inbox: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in inbox.split_inclusive('\n') {
        // BORROW: `line` is a slice of `inbox`; we never retain it past
        // the loop iteration.
        let stripped = line.strip_suffix('\n').unwrap_or(line);
        if stripped.trim().is_empty() {
            // Blank line — close out the current entry if non-empty.
            if !current.trim().is_empty() {
                out.push(current.trim().to_owned());
            }
            current.clear();
        } else {
            current.push_str(line);
        }
    }
    // EXPLICIT: trailing chunk without a closing blank line still
    // counts as an entry (defensive against hand-edits that omit the
    // final `\n\n`).
    if !current.trim().is_empty() {
        out.push(current.trim().to_owned());
    }
    out
}

/// Find the [`Topic`] matching `slug`.
fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic> {
    // BORROW: returns a shared reference into the caller's Vec; no
    // ownership transfer.
    topics
        .iter()
        .find(|t| t.slug == slug)
        .ok_or_else(|| anyhow!("topic `{slug}` not found under __threads__/"))
}

/// Resolve the cycle dir that should host `INBOX-consumed.md` for
/// this ack call.
///
/// Mid-cycle (the natural case): use `latest_cycle(topic)` because
/// `begin-cycle` has already created `cycles/cycle-NNN/` for the
/// in-progress cycle.
///
/// Defensive (no cycles on disk yet): use `next_cycle_number(topic)`
/// — the slot the upcoming `begin-cycle` will create — and create
/// the directory now so the archive write succeeds.
fn resolve_archive_target(topic: &Topic) -> Result<(u32, std::path::PathBuf)> {
    let cycle_n = match latest_cycle(topic)? {
        Some(n) => n,
        None => next_cycle_number(topic)?,
    };
    let cycle_dir = cycle_dir_path(topic, cycle_n);
    fs::create_dir_all(&cycle_dir).with_context(|| {
        format!(
            "failed to create cycle dir `{}` for INBOX archive",
            cycle_dir.display()
        )
    })?;
    Ok((cycle_n, cycle_dir.join("INBOX-consumed.md")))
}

/// Core flock-protected ack: read, verify, archive, rewrite.
///
/// Returns the number of entries acked on success. INBOX is left
/// untouched on every error path (we only call `set_len(0)` after the
/// archive write succeeds).
fn ack_under_lock(topic: &Topic, items: &[String], archive_path: &Path) -> Result<usize> {
    use fs2::FileExt as _;

    // Empty `items` is a no-op short-circuit — no need to acquire the
    // lock or touch the archive file.
    if items.is_empty() {
        return Ok(0);
    }

    let inbox_path = &topic.inbox_path;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(inbox_path)
        .with_context(|| format!("failed to open INBOX `{}`", inbox_path.display()))?;
    file.lock_exclusive()
        .with_context(|| format!("failed to flock INBOX `{}`", inbox_path.display()))?;

    // Guard releases the flock on every exit path. We clone the OS
    // handle so the guard owns its own `File` while the rest of the
    // function continues using `file` mutably for I/O. `unlock` on
    // either handle releases the same advisory lock.
    let lock_handle = file
        .try_clone()
        .with_context(|| format!("failed to clone handle for `{}`", inbox_path.display()))?;
    struct LockGuard(fs::File);
    impl Drop for LockGuard {
        fn drop(&mut self) {
            // Ignore failures — already on the unwind path.
            let _ = fs2::FileExt::unlock(&self.0);
        }
    }
    let _guard = LockGuard(lock_handle);

    // Read entire current content under the lock.
    file.seek(SeekFrom::Start(0))
        .with_context(|| format!("failed to seek INBOX `{}`", inbox_path.display()))?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .with_context(|| format!("failed to read INBOX `{}`", inbox_path.display()))?;

    // Hash every current entry once.
    let entries = split_entries(&content);
    let entry_hashes: Vec<String> = entries.iter().map(|e| entry_digest(e)).collect();

    // Verify all requested items match a current entry. We refuse on
    // ANY mismatch — partial acks would leave the LLM's idea of the
    // INBOX out of sync with disk.
    let live: HashSet<&str> = entry_hashes.iter().map(String::as_str).collect();
    let mut unmatched: Vec<&str> = Vec::new();
    for item in items {
        // BORROW: `item` is a `&String`; we read its `&str` view to
        // probe the set without cloning.
        if !live.contains(item.as_str()) {
            unmatched.push(item.as_str());
        }
    }
    if !unmatched.is_empty() {
        return Err(anyhow!(
            "{count} INBOX item id(s) did not match any current entry: {ids}; \
             INBOX left untouched. Re-read INBOX to obtain fresh ids.",
            count = unmatched.len(),
            ids = unmatched.join(", "),
        ));
    }

    // Partition entries into kept / archived in original order.
    let acked_set: HashSet<&str> = items.iter().map(String::as_str).collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut archived: Vec<&str> = Vec::new();
    for (entry, hash) in entries.iter().zip(entry_hashes.iter()) {
        // BORROW: both vecs hold shared slices into the local `entries`
        // / `entry_hashes` vectors which outlive this scope.
        if acked_set.contains(hash.as_str()) {
            archived.push(entry.as_str());
        } else {
            kept.push(entry.as_str());
        }
    }

    // Write the archive FIRST so a partial failure leaves INBOX intact
    // (and re-running the ack will produce the same archive bytes —
    // multi-pass appends are idempotent under the digest scheme).
    append_archive(archive_path, &archived)
        .with_context(|| format!("failed to write archive `{}`", archive_path.display()))?;

    // Rewrite INBOX in-place under the same flock. Truncate +
    // seek-to-zero + write keeps the inode stable so concurrent
    // appenders blocked on `flock` find the same file when they
    // wake.
    let new_content = render_inbox(&kept);
    file.set_len(0)
        .with_context(|| format!("failed to truncate INBOX `{}`", inbox_path.display()))?;
    file.seek(SeekFrom::Start(0))
        .with_context(|| format!("failed to rewind INBOX `{}`", inbox_path.display()))?;
    file.write_all(new_content.as_bytes())
        .with_context(|| format!("failed to write INBOX `{}`", inbox_path.display()))?;
    file.sync_data()
        .with_context(|| format!("failed to sync INBOX `{}`", inbox_path.display()))?;
    Ok(archived.len())
}

/// Render the kept entries into the on-disk INBOX shape: each entry
/// followed by a single blank line, matching
/// [`crate::topics::append_inbox`]'s shape so future hashes line up.
fn render_inbox(kept: &[&str]) -> String {
    let mut out = String::new();
    for entry in kept {
        out.push_str(entry);
        // Two newlines: one to close the entry, one for the blank
        // separator. Mirrors the trailing `\n\n` that `append_inbox`
        // emits per block.
        out.push_str("\n\n");
    }
    out
}

/// Build and create the `chore(<slug>): consume <N> inbox item(s) for
/// cycle-NNN` audit-trail commit on the current branch via libgit2.
///
/// The commit's tree is HEAD's tree with two paths overlaid:
/// - `__threads__/<slug>/INBOX.md` (now-cleared content);
/// - `__threads__/<slug>/cycles/cycle-NNN/INBOX-consumed.md` (the
///   archive that `ack_under_lock` just wrote).
///
/// All other paths (including unrelated staged changes the PI may
/// have in their on-disk index) are inherited verbatim from HEAD's
/// tree because we use a *scratch* `git2::Index` seeded from HEAD —
/// the on-disk index is never read for the commit's tree.
///
/// libgit2 commits do not run hooks, mirroring the bypass used by
/// [`crate::commands::pi::init`] / [`crate::commands::pi::ack`].
///
/// After the commit, the on-disk index is refreshed for the two
/// committed paths so the working-tree view of `git status` (and any
/// later `repo.statuses` call within this same process) does not
/// flag them as `INDEX_DELETED` against the new HEAD tree.
///
/// Returns `(Some(sha), [INBOX_rel, INBOX-consumed_rel])` on success.
fn commit_inbox_ack(
    repo: &Repository,
    topic: &Topic,
    cycle_n: u32,
    acked: usize,
    author: Option<&AuthorOverride>,
) -> Result<(Option<String>, Vec<String>)> {
    // Sanity check: the repo must have a workdir (we read files from
    // the topic root via absolute paths anchored at `topic.inbox_path`,
    // not via `repo.workdir()`, so this is purely a guard against a
    // bare repo invocation).
    if repo.workdir().is_none() {
        return Err(anyhow!(
            "repository has no workdir; cannot commit inbox-ack"
        ));
    }

    // Compute project-root-relative paths. `cycle_dir_path` returns an
    // absolute path; we build the relative form directly under
    // `__threads__/<slug>/...` rather than `strip_prefix`-ing against
    // `repo.workdir()`. On macOS the workdir often resolves to
    // `/private/var/...` while the input path is `/var/...`, so a
    // strip-prefix would spuriously fail. The relative form is
    // unambiguous because both paths are by construction rooted at
    // `__threads__/<slug>/`.
    let topic_rel = Path::new("__threads__").join(&topic.slug);
    let inbox_rel = topic_rel.join("INBOX.md");
    let archive_abs = cycle_dir_path(topic, cycle_n).join("INBOX-consumed.md");
    let archive_rel = topic_rel
        .join("cycles")
        .join(crate::cycles::cycle_dir_name(cycle_n))
        .join("INBOX-consumed.md");

    // Seed the scratch index from HEAD's tree — same idiom as
    // `commands::pi::ack::commit_pending_pi_edits`. The first ack on a
    // freshly-initialised repo with no HEAD yet results in an empty
    // scratch index; the two overlay entries become the entire tree.
    let head_tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
    let mut scratch = git2::Index::new().context("failed to create scratch index")?;
    if let Some(tree) = &head_tree {
        scratch
            .read_tree(tree)
            .context("failed to seed scratch index from HEAD tree")?;
    }

    // Overlay both paths via `repo.blob` + manual `IndexEntry`. We
    // cannot rely on `Index::add_path` here because a fresh
    // `Index::new()` has no workdir association; the blob-based form
    // makes the staging filesystem-independent.
    let inbox_abs = topic.inbox_path.clone();
    overlay_path_into_scratch(repo, &mut scratch, &inbox_rel, &inbox_abs)
        .with_context(|| format!("failed to overlay `{}` into scratch index", inbox_rel.display()))?;
    overlay_path_into_scratch(repo, &mut scratch, &archive_rel, &archive_abs)
        .with_context(|| format!("failed to overlay `{}` into scratch index", archive_rel.display()))?;

    let tree_oid = scratch
        .write_tree_to(repo)
        .context("failed to write tree from scratch index")?;
    let tree = repo
        .find_tree(tree_oid)
        .context("failed to look up tree for inbox-ack commit")?;

    let sig = crate::identity::agent_signature(repo, author)
        .context("failed to build inbox-ack commit signature")?;

    let parent_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    // BORROW: collect a `Vec<&Commit>` so libgit2's `commit` API can
    // take a slice of borrows. The Vec drops at function exit.
    let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

    let summary = format!("consume {acked} inbox item(s) for cycle-{cycle_n:03}");
    let message = format_message(CommitType::Chore, &topic.slug, &summary);
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, &message, &tree, &parents)
        .context("failed to create inbox-ack commit")?;

    // Refresh the on-disk index for the two committed paths so this
    // process's later `repo.statuses` calls do not flag them as
    // INDEX_DELETED against the new HEAD tree. Same defensive shape as
    // `commands::pi::init` post-commit.
    let mut on_disk_index = repo
        .index()
        .context("failed to load on-disk index for refresh")?;
    on_disk_index
        .add_path(&inbox_rel)
        .with_context(|| format!("failed to refresh on-disk index for `{}`", inbox_rel.display()))?;
    on_disk_index
        .add_path(&archive_rel)
        .with_context(|| format!("failed to refresh on-disk index for `{}`", archive_rel.display()))?;
    on_disk_index
        .write()
        .context("failed to write refreshed on-disk index")?;

    let files = vec![
        inbox_rel.to_string_lossy().into_owned(),
        archive_rel.to_string_lossy().into_owned(),
    ];
    Ok((Some(oid.to_string()), files))
}

/// Overlay one absolute working-tree path into `scratch` at the given
/// repo-relative path via `repo.blob` + manual [`git2::IndexEntry`].
///
/// Mirrors the per-path leg of
/// [`crate::commands::pi::ack::commit_pending_pi_edits`]: we read the
/// file bytes, write them as a blob, then construct an `IndexEntry`
/// pointing at that blob. Bypasses `Index::add_path`'s workdir
/// requirement (a fresh `Index::new()` has no workdir).
fn overlay_path_into_scratch(
    repo: &Repository,
    scratch: &mut git2::Index,
    rel_path: &Path,
    abs_path: &Path,
) -> Result<()> {
    let bytes = fs::read(abs_path)
        .with_context(|| format!("failed to read `{}`", abs_path.display()))?;
    let blob_oid = repo
        .blob(&bytes)
        .with_context(|| format!("failed to write blob for `{}`", rel_path.display()))?;
    // BORROW: `to_string_lossy()` allocates only on non-UTF-8 paths
    // (never the case for `__threads__/<slug>/...`); the resulting Cow
    // is consumed immediately into the entry's owned byte vec.
    let path_str = rel_path.to_string_lossy();
    // CAST: usize → u32, file size on a sane filesystem fits in u32
    // (INBOX archives are short markdown). A >4 GiB INBOX would imply
    // a bug elsewhere; truncation here would silently mismatch the
    // index entry's `file_size` against the blob.
    #[allow(clippy::cast_possible_truncation)]
    let file_size = bytes.len() as u32;
    let entry = git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        // EXPLICIT: `0o100_644` is the canonical git mode for a
        // regular non-executable file blob.
        mode: 0o100_644,
        uid: 0,
        gid: 0,
        file_size,
        id: blob_oid,
        flags: 0,
        flags_extended: 0,
        path: path_str.as_bytes().to_vec(),
    };
    scratch
        .add(&entry)
        .with_context(|| format!("failed to stage `{}` in scratch index", rel_path.display()))?;
    Ok(())
}

/// Append the archived entries to `INBOX-consumed.md` (creating the
/// file if missing). Each entry is followed by a blank line so
/// successive multi-pass acks within one cycle produce a readable
/// audit trail.
fn append_archive(path: &Path, archived: &[&str]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create archive parent dir `{}`",
                    parent.display()
                )
            })?;
        }
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("failed to open archive `{}`", path.display()))?;
    for entry in archived {
        f.write_all(entry.as_bytes())
            .with_context(|| format!("failed to write archive entry to `{}`", path.display()))?;
        f.write_all(b"\n\n")
            .with_context(|| format!("failed to write archive separator to `{}`", path.display()))?;
    }
    f.sync_data()
        .with_context(|| format!("failed to sync archive `{}`", path.display()))?;
    Ok(())
}
