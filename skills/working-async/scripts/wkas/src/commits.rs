//! Centralised Conventional Commits message formatting for `wkas`.
//!
//! Every commit produced by `wkas` itself flows through
//! [`format_message`] so the scope discipline ("scope = topic slug") and
//! the type prefix stay uniform across all command handlers. The
//! `committing-changes` skill is the single source of truth for the
//! commit-message conventions; this module's job is to make `wkas`'s
//! own commits trivially conform to them so the skill can ratify any
//! `wkas`-authored history without per-handler audits.
//!
//! ## Audience
//!
//! Only `wkas`'s own commits go through this helper. Intra-cycle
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
//! - `<scope>` is the topic slug for `wkas`-authored commits. The
//!   helper does not validate the scope; callers are expected to pass
//!   a slug that already matches the `^[a-z][a-z0-9_-]*$` regex
//!   enforced at `wkas init` time.
//! - `<summary>` is the imperative one-line description, no trailing
//!   period.

use std::fmt;

/// Conventional Commits type prefixes used by `wkas`.
///
/// Subset of the full Conventional Commits taxonomy, restricted to the
/// types that show up in `wkas`-authored history. Adding a new variant
/// is a deliberate review point — both the audit test in
/// `tests/commit_format.rs` and the `committing-changes` skill's
/// commitlint config are kept in lockstep with this enum.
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
        };
        f.write_str(s)
    }
}

/// Build a Conventional Commits header for a `wkas`-authored commit.
///
/// Returns `"<type>(<scope>): <summary>"`. The helper performs no
/// validation: callers are responsible for passing a slug-shaped scope
/// (lowercase ASCII letters / digits / `_` / `-`, leading letter) and
/// a single-line summary with no trailing period. The audit test in
/// `tests/commit_format.rs` walks `git log` to assert every
/// `wkas`-authored commit conforms to the expected regex.
#[must_use]
pub fn format_message(commit_type: CommitType, scope: &str, summary: &str) -> String {
    format!("{commit_type}({scope}): {summary}")
}
