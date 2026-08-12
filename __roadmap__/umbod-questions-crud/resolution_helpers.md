# Resolution helpers: matcher + topic-from-HEAD

**Goal**: Establish exactly one implementation per resolution axis — pattern matching in a new `src/matcher.rs`, topic-from-HEAD inference in `git_ops` — and retire the inline copies that exist today (plan D8, D9, D16). [V] because it refactors the security-relevant `check_intent_write_protection`.
**Pre-conditions**:
- [ ] `sed -n '503,510p' skills/umbod/scripts/umbod/src/validate.rs | grep -q 'starts_with("topic/")'` → PASS (the inline copy to absorb still exists).
- [ ] `grep -q "pub fn working_branch" skills/umbod/scripts/umbod/src/git_ops.rs` → PASS (sibling helper exists for placement).
- [ ] No `src/matcher.rs` yet: `test ! -f skills/umbod/scripts/umbod/src/matcher.rs` → PASS (greenfield).
**Success Gates**:
- ⬜ [static] `grep -q "pub fn resolve_topic_pattern" src/matcher.rs` and `grep -q "pub fn topic_slug_from_head" src/git_ops.rs`.
- ⬜ [static] Consolidation happened: `grep -q "topic_slug_from_head" src/validate.rs && ! grep -q 'starts_with("topic/")' src/validate.rs`.
- ⬜ [run] Four named `topic_slug_from_head` behaviour tests pass: some-on-topic-branch, none-on-main, none-detached, none-zero-commits.
- ⬜ [run] Matcher units pass: glob, prefix, substring, exact-shortcut, no-match, ambiguous.
**References**: Approved plan §"Topic-from-HEAD lives in git_ops" and §matcher; decisions D8/D9/D16. Existing pattern precedent: `src/validate.rs:500-510`; helper neighbour `src/git_ops.rs:356`.

## Step 1: Pattern matcher module
**Goal**: One glob/prefix/substring matcher used by every read filter and both mutation verbs.
**Implementation Logic**:
Add `pub mod matcher;` to `src/lib.rs`. Implement `topic_pattern_matches(slug, pattern) -> bool` and `id_pattern_matches(canonical_id, pattern) -> bool` (permissive booleans for reads: exact | glob | substring/prefix), translating `*`/`?` globs to anchored `regex::Regex` (reuse the existing `regex` dependency — no new crate). Implement `resolve_topic_pattern(&[Topic], pattern) -> Result<&Topic, TopicMatchError>` for mutations: exact-slug short-circuit → glob → substring; 0 hits → `NoMatch`, >1 → `Ambiguous{candidates}` (list every candidate). Build `resolve_topic_pattern` on top of `topic_pattern_matches` so one algorithm underlies both call sites. Id matching runs post-canonicalization so `Q-1*` and stored `Q-001` cannot diverge.
**Deliverables**: `src/matcher.rs`: `topic_pattern_matches`, `id_pattern_matches`, `resolve_topic_pattern`, `TopicMatchError{NoMatch,Ambiguous}`; `src/lib.rs` (`pub mod matcher;`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && grep -q "pub fn resolve_topic_pattern" src/matcher.rs` (expected: PASS)
**Commit**: `feat(umbod-matcher): add shared topic/id pattern matcher`

## Step 2: topic_slug_from_head + absorb the inline copy
**Goal**: One place that knows how a topic branch is spelled, replacing the open-coded gate in validate.
**Implementation Logic**:
Add `pub fn topic_slug_from_head(repo: &Repository) -> Option<String>` to `src/git_ops.rs` beside `working_branch()`: `Some(slug)` when HEAD is on `topic/<slug>`, `None` for any other branch, detached HEAD, or a repo with no commits. Refactor `check_intent_write_protection` (`src/validate.rs:503-510`) to `if topic_slug_from_head(repo).is_none() { return Ok(()) }` — behaviour-preserving, since `Option` collapses the two no-op cases (detached, absent HEAD) the inline version handled with separate branches. This is the security-relevant change the verifier attacks.
**Deliverables**: `src/git_ops.rs` (`topic_slug_from_head`); `src/validate.rs` (`check_intent_write_protection` calling the helper, inline `starts_with("topic/")` gate removed).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && grep -q topic_slug_from_head src/validate.rs && ! grep -q 'starts_with("topic/")' src/validate.rs` (expected: PASS)
**Commit**: `refactor(umbod-gitops): add topic_slug_from_head, absorb validate inline copy`

## Step 3: Behaviour tests for both helpers
**Goal**: Prove the matcher's branches and, especially, that the write-protection refactor is behaviour-preserving across all four HEAD states.
**Implementation Logic**:
Matcher unit tests: glob (`Q-01*`), bare prefix (`Q-01`), substring topic, exact-shortcut (exact slug never ambiguous even when a substring of another), no-match, ambiguous-lists-all-candidates. Four named `topic_slug_from_head` tests, each constructed by hand: `_some_on_topic_branch`, `_none_on_main`, `_none_detached`, `_none_zero_commits` (the zero-commit case needs `repo.head()` to return `Err` — the state most likely to be silently skipped). A behaviour-preservation test that `check_intent_write_protection` still no-ops in both the detached and zero-commit cases it used to handle separately.
**Deliverables**: `tests/` (matcher units; `topic_slug_from_head` four-state suite; `check_intent_write_protection` behaviour-preservation test).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test topic_slug_from_head 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-matcher): matcher units + four-state topic_slug_from_head`
