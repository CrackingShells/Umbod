//! Shared topic/id pattern matching.
//!
//! v0.8.0 introduces pattern-based topic/id resolution (and `-t`-optional
//! topic inference) across `umbod ask`/`answer`/`questions`. Rather than
//! scatter matching logic across each subcommand, this module establishes
//! ONE implementation per resolution axis:
//!
//! - [`topic_pattern_matches`] / [`id_pattern_matches`] are permissive
//!   booleans for READ paths: a topic (or question) either matches a
//!   pattern or it does not, and callers are free to show every match.
//! - [`resolve_topic_pattern`] is the stricter MUTATION-facing resolver:
//!   it must land on exactly one topic, or refuse with a diagnosable
//!   [`TopicMatchError`].
//!
//! Both surfaces share one matching algorithm — [`resolve_topic_pattern`]
//! is built directly on top of [`topic_pattern_matches`] (filter + count)
//! so the read and write paths cannot silently diverge.
//!
//! ## Pattern shapes
//!
//! A pattern is interpreted in one of three ways, decided by its shape:
//!
//! 1. **Exact** — the pattern equals the candidate string. For topics
//!    this is also the [`resolve_topic_pattern`] short-circuit: an exact
//!    slug match is never ambiguous, even when the same string is also a
//!    substring of another topic's slug.
//! 2. **Glob** — the pattern contains `*` or `?`. It is translated to an
//!    anchored [`regex::Regex`] (`*` → `.*`, `?` → `.`, everything else
//!    escaped) and matched against the whole candidate string.
//! 3. **Plain** — no glob metacharacters. Topics fall back to a
//!    substring test; question IDs fall back to a prefix test (IDs are
//!    ordered, zero-padded ranks, so "everything starting with `Q-01`"
//!    is the useful plain-pattern semantics there).
//!
//! Id matching always runs against the *canonical* zero-padded form
//! (`Q-001`, not `Q-1`) — callers must pass [`crate::questions::Question::id`]
//! (or another value produced by
//! [`crate::questions::format_q_id`]) as `canonical_id`, never a
//! caller-typed id, so `Q-01*` and the stored `Q-001` cannot diverge on
//! padding width.

use regex::Regex;

use crate::topics::Topic;

/// True iff `pattern` contains a glob metacharacter (`*` or `?`).
fn is_glob(pattern: &str) -> bool {
    pattern.contains('*') || pattern.contains('?')
}

/// Translate a glob pattern to an anchored [`Regex`] matching the whole
/// candidate string: `*` becomes `.*`, `?` becomes `.`, every other
/// character is escaped via [`regex::escape`] so glob-adjacent regex
/// metacharacters (`.`, `+`, `(`, …) in the literal portions of the
/// pattern are treated literally.
///
/// # Panics
///
/// Never — the translated pattern is built exclusively from escaped
/// literals and the two known-good `.*`/`.` substitutions, so it always
/// compiles.
fn glob_to_anchored_regex(pattern: &str) -> Regex {
    let mut source = String::from("^");
    for c in pattern.chars() {
        match c {
            '*' => source.push_str(".*"),
            '?' => source.push('.'),
            other => source.push_str(&regex::escape(&other.to_string())),
        }
    }
    source.push('$');
    Regex::new(&source).expect("glob-derived pattern must compile to a valid regex")
}

/// Permissive READ predicate: does `pattern` select the topic `slug`?
///
/// - Glob pattern (contains `*`/`?`): anchored regex match against the
///   whole `slug`.
/// - Plain pattern: substring test (`slug.contains(pattern)`), which
///   also covers the exact-match case since any string is a substring
///   of itself.
///
/// This is the shared boolean underlying both `umbod questions --topic
/// <pattern>`-style reads (show every match) and
/// [`resolve_topic_pattern`]'s stricter single-match resolution.
#[must_use]
pub fn topic_pattern_matches(slug: &str, pattern: &str) -> bool {
    if is_glob(pattern) {
        glob_to_anchored_regex(pattern).is_match(slug)
    } else {
        slug.contains(pattern)
    }
}

/// Permissive READ predicate: does `pattern` select the question whose
/// canonical zero-padded id is `canonical_id`?
///
/// - Glob pattern (contains `*`/`?`): anchored regex match against the
///   whole `canonical_id`.
/// - Plain pattern: exact-or-prefix test (`canonical_id == pattern ||
///   canonical_id.starts_with(pattern)`) — `Q-01` selects `Q-010`
///   through `Q-019` (and `Q-01` itself, were it a valid rank).
///
/// `canonical_id` MUST already be in the zero-padded canonical form
/// (see the module docs); this function does not renormalize it.
#[must_use]
pub fn id_pattern_matches(canonical_id: &str, pattern: &str) -> bool {
    if is_glob(pattern) {
        glob_to_anchored_regex(pattern).is_match(canonical_id)
    } else {
        canonical_id == pattern || canonical_id.starts_with(pattern)
    }
}

/// Resolution failure for [`resolve_topic_pattern`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TopicMatchError {
    /// No enumerated topic matched `pattern`.
    #[error("no topic matches `{0}`")]
    NoMatch(String),
    /// More than one enumerated topic matched `pattern`. `candidates`
    /// lists every matching slug (not just the first two) so the
    /// caller can print the full disambiguation set in one shot.
    #[error("`{pattern}` matches {candidates:?} — ambiguous, use an exact slug")]
    Ambiguous {
        /// The pattern that produced more than one match.
        pattern: String,
        /// Every topic slug that matched `pattern`, in enumeration order.
        candidates: Vec<String>,
    },
}

/// Resolve `pattern` to exactly one topic among `topics` for MUTATING
/// commands, where landing on the wrong topic (or silently picking one
/// of several candidates) is a correctness hazard rather than a display
/// choice.
///
/// Resolution order:
/// 1. **Exact-slug short-circuit**: if any topic's `slug` equals
///    `pattern` exactly, return it immediately — an exact slug is never
///    ambiguous, even if it also happens to be a substring of another
///    topic's slug (e.g. `pattern == "foo"` with topics `["foo",
///    "foobar"]` resolves to `"foo"` without consulting `"foobar"` at
///    all).
/// 2. Otherwise, filter `topics` through [`topic_pattern_matches`] (glob
///    if `pattern` has metacharacters, substring otherwise) and count:
///    - 0 matches → [`TopicMatchError::NoMatch`].
///    - 1 match → that topic.
///    - \>1 matches → [`TopicMatchError::Ambiguous`], listing every
///      matching slug.
///
/// # Errors
///
/// See [`TopicMatchError`].
pub fn resolve_topic_pattern<'a>(
    topics: &'a [Topic],
    pattern: &str,
) -> Result<&'a Topic, TopicMatchError> {
    if let Some(exact) = topics.iter().find(|t| t.slug == pattern) {
        return Ok(exact);
    }

    let mut matches = topics
        .iter()
        .filter(|t| topic_pattern_matches(&t.slug, pattern));

    let Some(first) = matches.next() else {
        return Err(TopicMatchError::NoMatch(pattern.to_owned()));
    };
    let rest: Vec<&Topic> = matches.collect();
    if rest.is_empty() {
        return Ok(first);
    }

    let mut candidates: Vec<String> = vec![first.slug.clone()];
    candidates.extend(rest.into_iter().map(|t| t.slug.clone()));
    Err(TopicMatchError::Ambiguous {
        pattern: pattern.to_owned(),
        candidates,
    })
}
