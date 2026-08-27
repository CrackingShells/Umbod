# Shared Topic Resolution

**Goal**: Add one shared `find_topic` returning a typed `UmbodError::NotFound`, to replace 8 copy-pasted lookups at depth 1.
**Pre-conditions**:
- [ ] Baseline `cargo test --no-fail-fast` green on the branch point
- [ ] The 8 duplicate sites still match R02's corrected inventory (4 named helpers + 4 inlined)
**Success Gates**:
- ⬜ `cargo test --lib find_topic` matches at least 2 tests and passes (verified to match 0 before this leaf, so the filter proves the deliverable exists)
- ⬜ `cargo test --no-fail-fast` green with the helper added and zero call sites edited
- ⬜ The helper is exact-slug matching only; no glob or prefix behaviour is introduced
**References**: [R02 §Scope Delta](../../__reports__/umbod-cli/04-shared_find_topic_helper_notice_v0.md) — the proposed signature and the 9-file list its own premise gets wrong

## Step 1: Add `find_topic` to `commands::shared`
**Goal**: Single-source the topic lookup with the documented `NotFound` exit code.
**Implementation Logic**:
Add `pub(crate) fn find_topic<'a>(topics: &'a [Topic], slug: &str) -> Result<&'a Topic, UmbodError>`
to `src/commands/shared/mod.rs`, returning
`UmbodError::NotFound(format!("topic \`{slug}\` not found under __threads__/"))` on a miss. Keep that
message byte-identical to the eight existing copies so no test or doc example shifts.
PLACEMENT, and why not `topics.rs`: R02 suggests a `topics::find_topic`. Do not do that. `src/topics.rs`
imports zero `crate::ux::error` and zero `anyhow`, and every public fn there returns its own
`TopicsResult`; it is a deliberately UX-agnostic domain layer. `commands/shared/mod.rs` is already
`UmbodError`-aware and already hosts `map_questions_error`, which is the precedent to follow.
Matching must stay EXACT-slug (`t.slug == slug`). `src/commands/llm/ask.rs:167`'s `resolve_topic()`
does glob/substring matching via `matcher::resolve_topic_pattern` and already returns typed errors —
it is a better pattern in the abstract, but adopting it here would change the matching behaviour of
eight commands, which is out of scope for a patch release. If you think that convergence is right,
report it as a finding; do not implement it.
Add a doc-comment section header distinguishing resolution helpers from the `map_*_error` mapping
helpers, so the module stays legible as it grows.
This step is ADDITIVE ONLY — do not touch any of the 8 call sites. They are owned by depth-1 leaves
whose files must not be edited here.
**Deliverables**: `src/commands/shared/mod.rs` — `pub(crate) fn find_topic`, plus `#[cfg(test)] mod tests` cases `find_topic_returns_matching_topic` and `find_topic_missing_slug_is_notfound_with_exit_4`
**Consistency Checks**: `cargo test --lib find_topic` (expected: PASS)
**Commit**: `refactor(shared): add shared find_topic returning typed E_NOTFOUND`

## Step 2: Confirm the helper is inert before adoption
**Goal**: Prove nothing regressed from the addition alone.
**Implementation Logic**:
Run the full suite. The helper has no callers yet, so the only risk is a compile-level or
dead-code-lint regression. Note that `tests/common/mod.rs` carries `#![allow(dead_code)]` for its own
reasons; a `pub(crate)` fn with no callers in `src/` may still trip an unused warning, and if the
crate denies warnings that is a real finding to report rather than silence with an ad-hoc `#[allow]`.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `test(shared): confirm find_topic addition leaves the suite green`
