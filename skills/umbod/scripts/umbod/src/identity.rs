//! Commit-author identity resolution for `umbod`-made commits.
//!
//! `umbod` writes commits on behalf of two roles — the human PI and the
//! LLM subordinate — and each commit must be attributed to the role of
//! the command that creates it. This module is the single source of that
//! resolution; callers pick the resolver matching their command's role.
//!
//! Both resolvers honour an explicit `--author` override first, then a
//! role-specific git-config source, then a synthetic fallback so commits
//! never fail on an unconfigured repo (tests run in temp repos that may
//! carry no git identity):
//!
//! - [`pi_signature`]: `--author` → git `user.name`/`user.email` →
//!   synthetic [`FALLBACK_NAME`] / [`FALLBACK_EMAIL`].
//! - [`agent_signature`]: `--author` → git `umbod.agent.name`/
//!   `umbod.agent.email` → synthetic fallback. The agent chain never
//!   reads `user.*`: an unconfigured agent degrades to the neutral
//!   `umbod` identity rather than being misattributed to the human PI.

use anyhow::{anyhow, Context as _, Result};
use git2::{Repository, Signature};

use crate::ux::error::UmbodError;

/// Synthetic author name used when no real identity is configured.
///
/// Sourced from the crate name so the bot identity tracks the binary.
const FALLBACK_NAME: &str = env!("CARGO_PKG_NAME");

/// Synthetic author email used when no real identity is configured. The
/// `.local` suffix is reserved for non-routable use, so it can never
/// resolve to a real mailbox.
const FALLBACK_EMAIL: &str = "umbod@invalid.local";

/// An explicit commit author supplied on the command line via `--author`.
///
/// Parsed from the git-standard `"A U Thor <author@example.com>"` form.
/// When present it wins over every configured source in both resolvers.
#[derive(Debug, Clone)]
pub struct AuthorOverride {
    /// Display name — the text before the final `<`.
    pub name: String,
    /// Email address — the text inside the trailing `<...>`.
    pub email: String,
}

impl AuthorOverride {
    /// Parse a git-style `"Name <email>"` author string.
    ///
    /// The email is the text inside the trailing `<...>`; the name is
    /// everything before it. Both are trimmed and must be non-empty.
    ///
    /// # Errors
    ///
    /// Returns [`UmbodError::InvalidArgument`] (exit `E_ARGUMENT`) when the
    /// string lacks a trailing `<...>` email, or when the name or email
    /// is empty after trimming.
    pub fn parse(s: &str) -> Result<Self> {
        // Peel the trailing `>` then split at the final `<` so display
        // names may themselves contain `<` without breaking parsing.
        let inner = s.trim().strip_suffix('>').ok_or_else(|| malformed(s))?;
        let (name, email) = inner.rsplit_once('<').ok_or_else(|| malformed(s))?;
        let (name, email) = (name.trim(), email.trim());
        if name.is_empty() || email.is_empty() {
            return Err(malformed(s));
        }
        Ok(Self {
            name: name.to_owned(),
            email: email.to_owned(),
        })
    }
}

/// Build the `E_ARGUMENT` error for a malformed `--author` string.
fn malformed(s: &str) -> anyhow::Error {
    anyhow!(UmbodError::InvalidArgument(format!(
        "invalid --author '{s}': expected \"Name <email>\""
    )))
}

/// Resolve the commit signature for a **PI** command.
///
/// Precedence: explicit `over` (`--author`) → git config `user.name` +
/// `user.email` → synthetic [`FALLBACK_NAME`] / [`FALLBACK_EMAIL`].
///
/// # Errors
///
/// Propagates the libgit2 failure if a [`Signature`] cannot be built
/// (e.g. a name/email containing a forbidden `<`, `>`, or newline).
pub fn pi_signature(repo: &Repository, over: Option<&AuthorOverride>) -> Result<Signature<'static>> {
    resolve(repo, over, "user.name", "user.email")
}

/// Resolve the commit signature for an **LLM agent** command.
///
/// Precedence: explicit `over` (`--author`) → git config
/// `umbod.agent.name` + `umbod.agent.email` → synthetic fallback. The
/// agent chain never falls back to `user.*`: an unconfigured agent
/// degrades to the neutral `umbod` identity rather than being
/// misattributed to the human PI.
///
/// # Errors
///
/// Propagates the libgit2 failure if a [`Signature`] cannot be built.
pub fn agent_signature(
    repo: &Repository,
    over: Option<&AuthorOverride>,
) -> Result<Signature<'static>> {
    resolve(repo, over, "umbod.agent.name", "umbod.agent.email")
}

/// Shared resolution chain: `--author` override → the named git-config
/// pair → synthetic fallback.
fn resolve(
    repo: &Repository,
    over: Option<&AuthorOverride>,
    name_key: &str,
    email_key: &str,
) -> Result<Signature<'static>> {
    if let Some(o) = over {
        return Signature::now(&o.name, &o.email)
            .context("failed to build commit signature from --author");
    }
    if let Some((name, email)) = config_pair(repo, name_key, email_key) {
        return Signature::now(&name, &email)
            .with_context(|| format!("failed to build commit signature from {name_key}/{email_key}"));
    }
    Signature::now(FALLBACK_NAME, FALLBACK_EMAIL)
        .context("failed to build synthetic commit signature")
}

/// Read a `(name, email)` pair from git config, returning `Some` only
/// when **both** keys are present and non-empty (both-or-nothing). A
/// half-configured pair is treated as unset so resolution falls through
/// to the next source rather than committing a half-real identity.
fn config_pair(repo: &Repository, name_key: &str, email_key: &str) -> Option<(String, String)> {
    let cfg = repo.config().ok()?;
    let name = cfg.get_string(name_key).ok()?;
    let email = cfg.get_string(email_key).ok()?;
    if name.trim().is_empty() || email.trim().is_empty() {
        return None;
    }
    Some((name, email))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_author() {
        let a = AuthorOverride::parse("A U Thor <author@example.com>").unwrap();
        assert_eq!(a.name, "A U Thor");
        assert_eq!(a.email, "author@example.com");
    }

    #[test]
    fn trims_surrounding_whitespace() {
        let a = AuthorOverride::parse("  Claude Opus  <noreply@anthropic.com>  ").unwrap();
        assert_eq!(a.name, "Claude Opus");
        assert_eq!(a.email, "noreply@anthropic.com");
    }

    #[test]
    fn rejects_missing_brackets() {
        assert!(AuthorOverride::parse("no brackets here").is_err());
    }

    #[test]
    fn rejects_empty_name() {
        assert!(AuthorOverride::parse("<a@b.com>").is_err());
    }

    #[test]
    fn rejects_empty_email() {
        assert!(AuthorOverride::parse("Name <>").is_err());
    }

    #[test]
    fn malformed_author_maps_to_e_argument() {
        let err = AuthorOverride::parse("bad").unwrap_err();
        let umbod = err
            .downcast_ref::<UmbodError>()
            .expect("parse error should carry a UmbodError");
        assert_eq!(umbod.code(), "E_ARGUMENT");
    }
}
