//! Centralised Conventional Commits message formatting for `umbod`.
//!
//! Every commit produced by `umbod` itself flows through
//! [`format_message`] so the scope discipline ("scope = topic slug") and
//! the type prefix stay uniform across all command handlers. The
//! `committing-changes` skill is the single source of truth for the
//! commit-message conventions; this module's job is to make `umbod`'s
//! own commits trivially conform to them so the skill can ratify any
//! `umbod`-authored history without per-handler audits.
//!
//! ## Audience
//!
//! Only `umbod`'s own commits go through this helper. Intra-cycle
//! commits authored by the LLM agent during a cycle are out of scope —
//! the agent runs the `committing-changes` skill itself for those. See
//! the leaf spec §"Conventional Commits scope discipline" (R01).
//!
//! ## Format
//!
//! `<type>(<scope>): <summary>`
//!
//! - `<type>` is a lowercase keyword from the [`CommitType`] enum
//!   (matches the Conventional Commits subset used by the
//!   `committing-changes` skill's commitlint config).
//! - `<scope>` is the topic slug for `umbod`-authored commits. The
//!   helper does not validate the scope; callers are expected to pass
//!   a slug that already matches the `^[a-z][a-z0-9_-]*$` regex
//!   enforced at `umbod init` time.
//! - `<summary>` is the imperative one-line description, no trailing
//!   period.

use std::fmt;

/// Conventional Commits type prefixes used by `umbod`.
///
/// Subset of the full Conventional Commits taxonomy, restricted to the
/// types that show up in `umbod`-authored history. Adding a new variant
/// is a deliberate review point — both the audit test in
/// `tests/commit_format.rs` and the `committing-changes` skill's
/// commitlint config must be kept in lockstep with this enum.
///
/// Note: [`CommitType::PiAck`] (rendered `pi-ack`) is a `umbod`-internal
/// type produced strictly by the `umbod ack` handler to mark commits
/// that capture pending PI-mailbox edits on `main`. It does NOT appear
/// in the `committing-changes` skill's playbook commitlint config —
/// human authors writing commits by hand should never emit `pi-ack`.
/// The audit test in `tests/commit_format.rs` is the single source of
/// truth that admits `pi-ack(<slug>): <description>` as a legal shape
/// for `umbod`-authored history.
#[allow(clippy::exhaustive_enums)]
// EXHAUSTIVE: this enum is matched at exactly one site (the `Display`
// impl below). Variants outside the Conventional Commits subset would
// fail the audit test in `tests/commit_format.rs` anyway, so any
// addition must update both the enum and the test atomically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitType {
    /// New feature or capability (`feat(...)`).
    Feat,
    /// Bug fix (`fix(...)`).
    Fix,
    /// Routine maintenance: cycle boundaries, state changes, priority
    /// updates (`chore(...)`).
    Chore,
    /// Documentation-only change (`docs(...)`).
    Docs,
    /// Internal restructuring with no behavioural change (`refactor(...)`).
    Refactor,
    /// Test-only addition or change (`test(...)`).
    Test,
    /// Whitespace / formatting (`style(...)`).
    Style,
    /// Build-system or tooling change (`build(...)`).
    Build,
    /// PI acknowledgement commit (`pi-ack(...)`) — `umbod`-internal.
    ///
    /// Produced exclusively by `umbod ack <topic>` when committing
    /// pending edits to the four PI-mailbox files (STATUS, INTENT,
    /// INBOX, QUESTIONS). Lets downstream tooling find PI-authored
    /// commits trivially via `git log --grep '^pi-ack'`. This variant
    /// is not part of the standard Conventional Commits taxonomy and
    /// is intentionally absent from the `committing-changes` skill's
    /// commitlint config.
    PiAck,
}

impl fmt::Display for CommitType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match *self {
            Self::Feat => "feat",
            Self::Fix => "fix",
            Self::Chore => "chore",
            Self::Docs => "docs",
            Self::Refactor => "refactor",
            Self::Test => "test",
            Self::Style => "style",
            Self::Build => "build",
            Self::PiAck => "pi-ack",
        };
        f.write_str(s)
    }
}

/// Build a Conventional Commits header for a `umbod`-authored commit.
///
/// Returns `"<type>(<scope>): <summary>"`. The helper performs no
/// validation: callers are responsible for passing a slug-shaped scope
/// (lowercase ASCII letters / digits / `_` / `-`, leading letter) and
/// a single-line summary with no trailing period. The audit test in
/// `tests/commit_format.rs` walks `git log` to assert every
/// `umbod`-authored commit conforms to the expected regex.
#[must_use]
pub fn format_message(commit_type: CommitType, scope: &str, summary: &str) -> String {
    format!("{commit_type}({scope}): {summary}")
}
