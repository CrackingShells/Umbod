//! Shared path-validation helpers.
//!
//! Two near-duplicate cwd-join helpers currently live in this crate:
//! `crate::config`'s private `absolutize_if_relative` and
//! `crate::commands::discover`'s private `absolutize_for_comparison` —
//! the latter's own doc comment admits it "mirrors crate::config's own
//! `absolutize_if_relative` policy". This module is the single shared
//! home for that policy going forward: [`absolutize`] plus a new
//! [`require_existing_dir`] built on top of it. Three other roadmap
//! leaves (out of scope here) migrate `config`'s and `discover`'s call
//! sites onto these functions; this leaf only lands the module itself.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

/// Absolutize `path` against the current working directory when it is
/// relative; return it unchanged when it is already absolute.
///
/// Deliberately NOT [`std::fs::canonicalize`]: canonicalizing would
/// resolve symlinks and require the path to already exist on disk,
/// neither of which is appropriate for every caller of this helper — a
/// path may legitimately point somewhere that does not exist yet (or
/// ever again). This matches the existing policy in both
/// `crate::config::absolutize_if_relative` and
/// `crate::commands::discover::absolutize_for_comparison`, which this
/// module is intended to eventually replace.
///
/// # Errors
///
/// Returns an error only if `path` is relative and the current working
/// directory cannot be resolved.
pub(crate) fn absolutize(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd = std::env::current_dir()
            .context("failed to resolve current working directory to absolutize a relative path")?;
        Ok(cwd.join(path))
    }
}

/// `require_existing_dir` failed because the (absolutized) path does not
/// exist or is not a directory.
///
/// Deliberately carries no `From<NotADirectory> for UmbodError`
/// blanket impl — mirrors the existing `TopicMatchError` pattern
/// (`crate::matcher::TopicMatchError`, mapped by two separate
/// `map_topic_match_error` functions in `src/commands/llm/ask.rs` and
/// `src/commands/pi/answer.rs`, each choosing a different
/// [`crate::ux::error::UmbodError`] variant for its own context). Each
/// future caller of [`require_existing_dir`] maps this error into
/// whichever `UmbodError` variant fits its own command, so the mapping
/// stays local instead of forcing one blanket policy on every caller.
///
/// The message wording (`"does not exist or is not a directory"`) is
/// pinned: a later leaf's tests assert on the literal substrings `"does
/// not exist"` and `"not a directory"`. Do not reword this without
/// checking those call sites.
#[derive(Debug, Clone, thiserror::Error)]
#[error("`{0}` does not exist or is not a directory")]
pub(crate) struct NotADirectory(pub PathBuf);

/// Absolutize `path` (via [`absolutize`]) and require the result to be
/// an existing directory.
///
/// # Composing `absolutize`'s `anyhow::Result` with this function's own
/// typed error
///
/// [`absolutize`] can only fail with an `anyhow::Error` (a cwd-read
/// failure) — a condition this function's own [`NotADirectory`] error
/// type cannot represent (it is specifically "this path is not a
/// directory", not "we could not even determine an absolute path to
/// check"). Collapsing that cwd-read failure into a `NotADirectory`
/// would misreport the actual cause. Rather than `.expect`-ing it away
/// (which the leaf spec explicitly rules out) or silently falling back
/// to the un-absolutized path (which would hide the failure), this
/// function returns `anyhow::Result<PathBuf>`: the rare cwd-read
/// failure propagates verbatim via `?` with its own `Context` message
/// intact, while the ordinary not-a-directory case is constructed as
/// `Err(NotADirectory(absolutized).into())` — `anyhow::Error` accepts
/// any `std::error::Error` (which `#[derive(thiserror::Error)]` gives
/// us), so the concrete [`NotADirectory`] is still recoverable by a
/// caller via `err.downcast_ref::<NotADirectory>()`, exactly like this
/// crate's own top-level dispatch already recovers a `UmbodError` out of
/// an `anyhow::Error` chain (see `main::format_error`). This keeps every
/// caller's `?`-based error handling working uniformly while still
/// giving callers who want to map specifically on "not a directory" a
/// concrete type to match against.
///
/// # Errors
///
/// Returns an error if the current working directory cannot be read
/// while absolutizing a relative `path` (propagated from [`absolutize`]),
/// or if the absolutized path does not exist or is not a directory (an
/// `anyhow::Error` wrapping [`NotADirectory`]).
pub(crate) fn require_existing_dir(path: &Path) -> Result<PathBuf> {
    let absolutized = absolutize(path)?;
    if absolutized.is_dir() {
        Ok(absolutized)
    } else {
        Err(NotADirectory(absolutized).into())
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn absolutize_relative_joins_onto_cwd() {
        let relative = PathBuf::from("some/relative/dir");
        let resolved = absolutize(&relative).expect("absolutize");
        let expected = std::env::current_dir().expect("cwd").join(&relative);
        assert_eq!(resolved, expected);
    }

    #[test]
    fn absolutize_absolute_is_returned_unchanged() {
        let absolute = PathBuf::from("/abs/does/not/need/to/exist");
        let resolved = absolutize(&absolute).expect("absolutize");
        assert_eq!(resolved, absolute);
    }

    #[test]
    fn require_existing_dir_on_real_tempdir_is_ok() {
        let dir = tempdir().expect("tempdir");
        let resolved = require_existing_dir(dir.path()).expect("require_existing_dir");
        assert_eq!(resolved, dir.path());
    }

    #[test]
    fn require_existing_dir_on_nonexistent_path_is_err_with_pinned_wording() {
        let dir = tempdir().expect("tempdir");
        let missing = dir.path().join("does-not-exist-here");
        let err = require_existing_dir(&missing).expect_err("missing path must error");
        let msg = err.to_string();
        assert!(
            msg.contains("does not exist"),
            "message must contain the pinned substring \"does not exist\"; got: {msg}"
        );
        assert!(
            msg.contains("not a directory"),
            "message must contain the pinned substring \"not a directory\"; got: {msg}"
        );
    }
}
