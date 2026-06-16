//! Commit-author identity resolution for `wkas`-made commits.
//!
//! `wkas` writes commits on behalf of two roles — the human PI and the
//! LLM subordinate — and each commit must be attributed to the role of
//! the command that creates it. This module is the single source of that
//! resolution; callers pick the resolver matching their command's role.
//!
//! Both resolvers honour an explicit `--author` override first, then a
//! role-specific git-config source, then a synthetic fallback so commits
//! never fail on an unconfigured repo (tests run in temp repos that may
//! carry no git identity). See [`pi_signature`] and [`agent_signature`]
//! (added alongside the resolvers).

use anyhow::{anyhow, Result};

use crate::ux::error::WkasError;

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
    /// Returns [`WkasError::InvalidArgument`] (exit `E_ARGUMENT`) when the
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
    anyhow!(WkasError::InvalidArgument(format!(
        "invalid --author '{s}': expected \"Name <email>\""
    )))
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
        let wkas = err
            .downcast_ref::<WkasError>()
            .expect("parse error should carry a WkasError");
        assert_eq!(wkas.code(), "E_ARGUMENT");
    }
}
