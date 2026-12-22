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
//! - [`resolve_slug_pattern`] (via [`resolve_topic_pattern_in_project`]) is the
//!   stricter MUTATION-facing resolver:
//!   it must land on exactly one topic, or refuse with a diagnosable
//!   [`TopicMatchError`].
//! - [`canonicalize_q_id`] is the EXACT/CANONICAL axis for question ids:
//!   given a caller-typed id, it produces the one true zero-padded
//!   stored form (`Q-1` → `Q-001`). This is easy to confuse with
//!   [`id_pattern_matches`] (the glob/prefix READ axis just above) —
//!   the two answer different questions. `id_pattern_matches` asks "does
//!   this *already-canonical* id match a possibly-permissive pattern?"
//!   (zero or more results, used for display). `canonicalize_q_id` asks
//!   "what is the *one* canonical id a caller-typed shorthand refers
//!   to?" (a pure string rewrite, no matching against any question
//!   list at all — the caller still does its own exact lookup
//!   afterwards). Mutation call sites (`apply_mutation`, `umbod answer`,
//!   `umbod ask --revise`/`--withdraw`) use `canonicalize_q_id`
//!   specifically because landing on the wrong section is a correctness
//!   hazard, the same reasoning that keeps [`resolve_slug_pattern`]
//!   separate from [`topic_pattern_matches`] on the topic side.
//!
//! Both surfaces share one matching algorithm — [`resolve_slug_pattern`]
//! is built directly on top of [`topic_pattern_matches`] (filter + count)
//! so the read and write paths cannot silently diverge.
//!
//! ## Pattern shapes
//!
//! A pattern is interpreted in one of three ways, decided by its shape:
//!
//! 1. **Exact** — the pattern equals the candidate string. For topics
//!    this is also the [`resolve_slug_pattern`] short-circuit: an exact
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

use crate::questions::format_id;
use crate::topics::Topic;
use crate::ux::error::UmbodError;

/// Topic-slug regex applied by [`validate_slug`].
///
/// Matches `^[a-z][a-z0-9_-]*$` — lowercase ASCII letters, digits, `_`,
/// and `-`, with a leading letter. Mirrors the design plan §"Slug
/// constraints" so branch names, worktree paths, and ref names share a
/// single safe alphabet. Promoted from `commands::pi::init` (v0.8.x)
/// so `config`'s project-name validation shares the exact same
/// alphabet and error wording as topic slugs.
pub(crate) const SLUG_PATTERN: &str = r"^[a-z][a-z0-9_-]*$";

/// Validate `slug` against [`SLUG_PATTERN`].
///
/// # Errors
///
/// Returns [`UmbodError::InvalidArgument`] (`E_ARGUMENT`, exit 8) when
/// `slug` does not match `^[a-z][a-z0-9_-]*$`. The message text is
/// unchanged from the previous bare `anyhow!` — only the type changed —
/// since it is asserted verbatim in `src/config.rs`'s tests and appears
/// in `docs/cli.md` example captures.
pub(crate) fn validate_slug(slug: &str) -> anyhow::Result<()> {
    let re = Regex::new(SLUG_PATTERN)
        .expect("SLUG_PATTERN is a compile-time constant; regex compile cannot fail");
    if !re.is_match(slug) {
        return Err(UmbodError::InvalidArgument(format!(
            "invalid topic slug `{slug}`: must match {SLUG_PATTERN} \
             (lowercase letter, then letters / digits / `_` / `-`)"
        ))
        .into());
    }
    Ok(())
}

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
/// [`resolve_slug_pattern`]'s stricter single-match resolution.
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

/// Canonicalize a caller-typed id with `prefix` (`Q-`, `N-`) to its
/// zero-padded stored form.
///
/// `canonicalize_id("N-", "N-1")` resolves to `N-001` — the same
/// rank-parse-then-[`format_id`] rule `apply_mutation`/`next_q_id` have
/// always used. This is the EXACT/CANONICAL axis (see the module docs): a
/// pure string rewrite with no matching against any id list, distinct from
/// [`id_pattern_matches`] (the glob/prefix READ axis that tests an
/// *already-canonical* id against a pattern).
///
/// An id that does not parse as `<prefix><digits>` (already canonical, or
/// genuinely malformed) passes through unchanged — callers rely on their
/// own exact lookup to report "not found" rather than this function
/// guessing at an unrecognized shape.
#[must_use]
pub fn canonicalize_id(prefix: &str, id: &str) -> String {
    id.strip_prefix(prefix)
        .and_then(|s| s.parse::<u32>().ok())
        .map(|rank| format_id(prefix, rank))
        .unwrap_or_else(|| id.to_owned())
}

/// Canonicalize a caller-typed Q-ID to its zero-padded stored form
/// (`Q-1` → `Q-001`): the `Q-` wrapper over [`canonicalize_id`].
#[must_use]
pub fn canonicalize_q_id(q_id: &str) -> String {
    canonicalize_id("Q-", q_id)
}

/// Does zero-padding `pattern` (the same rewrite [`canonicalize_q_id`]
/// applies for mutations) land on a question id that is actually
/// present in `canonical_ids`?
///
/// This exists to explain — and defuse — the collision between this
/// module's two id axes: `umbod answer -i Q-1` canonicalizes to the
/// exact id `Q-001` via [`canonicalize_q_id`], while `umbod questions -i
/// Q-1` runs the same spelling through [`id_pattern_matches`] as a
/// *prefix* over the canonical zero-padded form — which selects the
/// whole `Q-1xx` hundred-range (`Q-100`..`Q-199`), not rank 1. Note this
/// is a *hundred*-range, unlike the `01x` **decade** a two-digit prefix
/// such as `Q-01` selects; the distinction matters because only the
/// three-digit-prefix case can be empty in a small project. In a project
/// whose ids never reach three digits (e.g. `Q-001`..`Q-015`), that
/// range is empty, so the
/// read-side query silently returns nothing even though the
/// mutation-side spelling would have hit `Q-001` exactly. Both
/// behaviours are correct per their own axis (see the module docs); this
/// function is the read-only bridge that lets an empty-result banner
/// name the id the caller probably meant, without ever naming one that
/// is not actually there.
///
/// Returns `None` when padding `pattern` doesn't change it (already
/// canonical, a glob, or a non-numeric shape — [`canonicalize_q_id`]
/// passes those through unchanged, so there is no new information to
/// offer), and `None` when no id in `canonical_ids` matches the padded
/// form (padding would not have helped — never suggest an id that isn't
/// there). Otherwise returns the matching canonical id.
#[must_use]
pub fn padded_id_hint<'a>(
    pattern: &str,
    canonical_ids: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let padded = canonicalize_q_id(pattern);
    if padded == pattern {
        return None;
    }
    canonical_ids
        .into_iter()
        .find(|id| id_pattern_matches(id, &padded))
        .map(str::to_owned)
}

/// Resolution failure for [`resolve_slug_pattern`].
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

/// Resolve `pattern` to exactly one slug among `slugs` for MUTATING
/// commands, where landing on the wrong topic (or silently picking one
/// of several candidates) is a correctness hazard rather than a display
/// choice.
///
/// Resolution order:
/// 1. **Exact-slug short-circuit**: if any slug equals `pattern`
///    exactly, return it immediately — an exact slug is never ambiguous,
///    even if it also happens to be a substring of another slug (e.g.
///    `pattern == "foo"` with slugs `["foo", "foobar"]` resolves to
///    `"foo"` without consulting `"foobar"` at all).
/// 2. Otherwise, filter `slugs` through [`topic_pattern_matches`] (glob
///    if `pattern` has metacharacters, substring otherwise) and count:
///    - 0 matches → [`TopicMatchError::NoMatch`].
///    - 1 match → that slug.
///    - \>1 matches → [`TopicMatchError::Ambiguous`], listing every
///      matching slug.
///
/// Takes bare slugs, not [`Topic`]s, so a topic with an unreadable
/// `STATUS.md` is still a candidate by name; see
/// [`resolve_topic_pattern_in_project`].
///
/// # Errors
///
/// See [`TopicMatchError`].
pub fn resolve_slug_pattern<'a>(
    slugs: &[&'a str],
    pattern: &str,
) -> Result<&'a str, TopicMatchError> {
    if let Some(exact) = slugs.iter().find(|s| **s == pattern) {
        return Ok(exact);
    }

    let mut matches = slugs
        .iter()
        .copied()
        .filter(|s| topic_pattern_matches(s, pattern));

    let Some(first) = matches.next() else {
        return Err(TopicMatchError::NoMatch(pattern.to_owned()));
    };
    let rest: Vec<&str> = matches.collect();
    if rest.is_empty() {
        return Ok(first);
    }

    let mut candidates: Vec<String> = vec![first.to_owned()];
    candidates.extend(rest.into_iter().map(str::to_owned));
    Err(TopicMatchError::Ambiguous {
        pattern: pattern.to_owned(),
        candidates,
    })
}

/// Resolve `pattern` to exactly one topic under `project_root`, matching
/// against directory names so that a topic with an unreadable
/// `STATUS.md` neither hides nor poisons the others.
///
/// Every directory under `__threads__/` is a candidate by name, parsed
/// or not, resolved by [`resolve_slug_pattern`]. A broken topic that
/// does not match is never reported; a broken topic that IS the match
/// fails with the error the strict walk always produced for it (naming
/// its `STATUS.md`).
///
/// # Errors
///
/// - [`UmbodError`] from [`crate::topics::TopicsError`] when
///   `__threads__/` is missing or unlistable, or the single match has an
///   unreadable `STATUS.md`.
/// - [`UmbodError`] from [`TopicMatchError`] when `pattern` matches no
///   topic or more than one.
pub fn resolve_topic_pattern_in_project(
    project_root: &std::path::Path,
    pattern: &str,
) -> Result<Topic, UmbodError> {
    let (topics, broken) = crate::topics::enumerate_topics_lenient(project_root)?;
    let mut slugs: Vec<&str> = topics
        .iter()
        .map(|t| t.slug.as_str())
        .chain(broken.iter().map(|b| b.slug.as_str()))
        .collect();
    // Healthy and broken topics are each sorted; merge into one
    // enumeration order so `Ambiguous` lists candidates as the strict
    // walk would have.
    slugs.sort_unstable();
    let slug = resolve_slug_pattern(&slugs, pattern)?.to_owned();
    if let Some(topic) = topics.into_iter().find(|t| t.slug == slug) {
        return Ok(topic);
    }
    match broken.into_iter().find(|b| b.slug == slug) {
        Some(b) => Err(b.into_error().into()),
        // Unreachable: `slug` came from the union of both lists.
        None => Err(TopicMatchError::NoMatch(pattern.to_owned()).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        canonicalize_q_id, id_pattern_matches, padded_id_hint, resolve_slug_pattern,
        topic_pattern_matches, TopicMatchError,
    };

    // --- topic_pattern_matches ----------------------------------------

    #[test]
    fn topic_pattern_matches_glob_is_anchored_not_substring() {
        // "foo-*" is a glob: it must match the whole slug via an
        // anchored regex, not merely appear somewhere inside it.
        assert!(topic_pattern_matches("foo-bar", "foo-*"));
        assert!(topic_pattern_matches("foo-", "foo-*"));
        assert!(!topic_pattern_matches("foobar", "foo-*"), "no literal `-` in the slug");
        assert!(!topic_pattern_matches("xfoo-bar", "foo-*"), "anchored at the start");
    }

    #[test]
    fn topic_pattern_matches_question_mark_matches_exactly_one_char() {
        assert!(topic_pattern_matches("cat", "c?t"));
        assert!(!topic_pattern_matches("ct", "c?t"));
        assert!(!topic_pattern_matches("caat", "c?t"));
    }

    #[test]
    fn topic_pattern_matches_plain_pattern_is_substring() {
        assert!(topic_pattern_matches("foobar", "oob"));
        assert!(!topic_pattern_matches("foobar", "zzz"));
    }

    #[test]
    fn topic_pattern_matches_exact_slug_is_a_substring_of_itself() {
        // Exact match is not a separate code path — a string is always
        // a substring of itself, so plain-pattern matching subsumes it.
        assert!(topic_pattern_matches("foo", "foo"));
    }

    // --- id_pattern_matches ---------------------------------------------

    #[test]
    fn id_pattern_matches_glob_matches_a_decade_of_ranks() {
        for n in 10..=19 {
            let id = format!("Q-0{n}");
            assert!(
                id_pattern_matches(&id, "Q-01*"),
                "{id} should match glob `Q-01*`"
            );
        }
        assert!(
            !id_pattern_matches("Q-020", "Q-01*"),
            "Q-020 is outside the 01x decade"
        );
        assert!(
            !id_pattern_matches("Q-001", "Q-01*"),
            "the glob is anchored on the padded digits — Q-001 is rank 1, not in the 01x decade"
        );
    }

    #[test]
    fn id_pattern_matches_bare_prefix_runs_against_the_canonical_padded_form() {
        // "Q-01" as a plain (non-glob) pattern is a prefix test against
        // the canonical zero-padded id — it selects the whole `01x`
        // decade, but does NOT select `Q-001` (rank 1), because the
        // canonical form pads to 3 digits and a naive same-width prefix
        // comparison would diverge.
        assert!(id_pattern_matches("Q-010", "Q-01"));
        assert!(id_pattern_matches("Q-019", "Q-01"));
        assert!(
            !id_pattern_matches("Q-001", "Q-01"),
            "Q-001 does not start with the literal string `Q-01`"
        );
    }

    #[test]
    fn id_pattern_matches_exact() {
        assert!(id_pattern_matches("Q-001", "Q-001"));
        assert!(!id_pattern_matches("Q-002", "Q-001"));
    }

    #[test]
    fn id_pattern_matches_no_match() {
        assert!(!id_pattern_matches("Q-001", "Q-999"));
    }

    // --- canonicalize_q_id ------------------------------------------------

    #[test]
    fn canonicalize_q_id_pads_unpadded_rank() {
        assert_eq!(canonicalize_q_id("Q-1"), "Q-001");
        assert_eq!(canonicalize_q_id("Q-42"), "Q-042");
    }

    #[test]
    fn canonicalize_q_id_already_canonical_is_unchanged() {
        assert_eq!(canonicalize_q_id("Q-001"), "Q-001");
    }

    #[test]
    fn canonicalize_q_id_non_numeric_suffix_passes_through() {
        // "Q-01x" does not parse as `Q-<digits>` — it must pass through
        // unchanged, not be silently coerced toward `Q-010` or any
        // other rank (that would be glob/prefix behaviour, which lives
        // in `id_pattern_matches`, not here).
        assert_eq!(canonicalize_q_id("Q-01x"), "Q-01x");
    }

    // --- padded_id_hint ---------------------------------------------------

    #[test]
    fn padded_id_hint_finds_the_exact_padded_id_when_present() {
        let ids = ["Q-001", "Q-002", "Q-015"];
        assert_eq!(
            padded_id_hint("Q-1", ids),
            Some("Q-001".to_owned()),
            "bare `Q-1` pads to `Q-001`, which is present",
        );
    }

    #[test]
    fn padded_id_hint_none_when_padding_would_not_help() {
        // Q-999 is already canonical (padding is a no-op), and no id in
        // the fixture is Q-999 either way — no amount of padding turns
        // this into a real hit.
        let ids = ["Q-001", "Q-002", "Q-015"];
        assert_eq!(padded_id_hint("Q-999", ids), None);
    }

    #[test]
    fn padded_id_hint_none_when_pattern_already_canonical() {
        // "Q-001" is already in canonical form — canonicalize_q_id is a
        // no-op, so there is nothing new to suggest even though the id
        // itself is present.
        let ids = ["Q-001"];
        assert_eq!(padded_id_hint("Q-001", ids), None);
    }

    #[test]
    fn padded_id_hint_none_for_glob_patterns() {
        // A glob pattern doesn't parse as `Q-<digits>`, so
        // canonicalize_q_id passes it through unchanged and the hint
        // never fires — globs already run against the canonical padded
        // form, so there is no collision to explain.
        let ids = ["Q-001", "Q-100"];
        assert_eq!(padded_id_hint("Q-1*", ids), None);
    }

    #[test]
    fn padded_id_hint_none_when_ids_list_is_empty() {
        assert_eq!(padded_id_hint("Q-1", std::iter::empty()), None);
    }

    // --- resolve_slug_pattern -------------------------------------------

    #[test]
    fn resolve_slug_pattern_exact_slug_never_ambiguous() {
        // "foo" is a substring of "foobar", so a naive substring filter
        // would find two candidates; the exact-slug short-circuit must
        // return "foo" directly instead.
        let slugs = ["foo", "foobar"];
        let resolved = resolve_slug_pattern(&slugs, "foo").expect("exact slug must resolve");
        assert_eq!(resolved, "foo");
    }

    #[test]
    fn resolve_slug_pattern_glob_disambiguates_by_count() {
        let slugs = ["alpha-1", "alpha-2", "beta"];
        let err = resolve_slug_pattern(&slugs, "alpha-*").unwrap_err();
        match err {
            TopicMatchError::Ambiguous { pattern, candidates } => {
                assert_eq!(pattern, "alpha-*");
                assert_eq!(candidates, vec!["alpha-1".to_owned(), "alpha-2".to_owned()]);
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }

    #[test]
    fn resolve_slug_pattern_substring_unique_match() {
        let slugs = ["alpha", "beta"];
        let resolved = resolve_slug_pattern(&slugs, "et").expect("unique substring match");
        assert_eq!(resolved, "beta");
    }

    #[test]
    fn resolve_slug_pattern_no_match() {
        let slugs = ["alpha", "beta"];
        let err = resolve_slug_pattern(&slugs, "zzz").unwrap_err();
        assert_eq!(err, TopicMatchError::NoMatch("zzz".to_owned()));
    }

    #[test]
    fn resolve_slug_pattern_ambiguous_lists_every_candidate_not_just_the_first_two() {
        let slugs = ["foobar", "foobaz", "foobaq", "qux"];
        let err = resolve_slug_pattern(&slugs, "foo").unwrap_err();
        match err {
            TopicMatchError::Ambiguous { candidates, .. } => {
                assert_eq!(
                    candidates,
                    vec![
                        "foobar".to_owned(),
                        "foobaz".to_owned(),
                        "foobaq".to_owned(),
                    ]
                );
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }
}
