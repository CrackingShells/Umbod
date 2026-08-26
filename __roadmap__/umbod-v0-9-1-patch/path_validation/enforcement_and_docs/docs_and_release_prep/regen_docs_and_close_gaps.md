# Regen Docs And Close Gaps

**Goal**: Regenerate `docs/cli.md` and its generator to be truthful to every code fix in this campaign, with no stale defect notes remaining.
**Pre-conditions**:
- [ ] Every other leaf in this campaign merged to the integration branch
**Success Gates**:
- ⬜ `cargo run --example regen_docs -- --check` passes; the stale `close` Note at `docs/cli.md:410-413` is gone or rewritten; `pause`/`resume`/`reopen` sections carry real captured refusal examples; `umbod project`'s Exit codes table includes the new `E_NOTFOUND`/`E_ARGUMENT` rows
**References**: plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 7

## Step 1: Fix the generator's capture logic
**Goal**: Make `examples/regen_docs.rs` capture real refusal examples for all four lifecycle verbs and remove stale disclaimers.
**Implementation Logic**:
`examples/regen_docs.rs:718-728` has a comment explaining why `reopen`'s refusal example is deliberately omitted ("a real defect... out of scope for this generator to fix") — that defect is now fixed by `misc_fixes/fix_refusal_exit_codes.md`. Remove the stale comment and add a real `run_expect_exit(&["reopen", topic], 7)` capture, mirroring `answer`'s existing pattern at `regen_docs.rs:1192-1193`. Separately, `docs/cli.md:410-413`'s `close` section carries a hand-authored Note ("the E_NOTFOUND mapping above, and an already-closed topic, currently surface as E_INTERNAL (15) instead...") describing the exact same now-fixed bug — this Note becomes false and must be removed or rewritten (it lives in hand-authored prose, not a generated block, so this is a direct hand-edit, not a regen-tool edit). Check `pause`/`resume`'s sections (their Exit-codes tables at `docs/cli.md:321`/`348` already optimistically claim `7 (E_REFUSED)`) for whether they need a real captured example added too, the same way `reopen`/`close` do — report back as a finding if this investigation contradicts what's described here, don't assume the premise is exactly right.
**Deliverables**: `examples/regen_docs.rs` (reopen/close/pause/resume capture logic), `docs/cli.md` §close (Note removed/rewritten — hand-edit, prose only)
**Consistency Checks**: `cargo run --example regen_docs -- --write` (expected: PASS)
**Commit**: `docs(cli): capture real refusal examples for all four lifecycle verbs`

## Step 2: Update the Projects and discover sections
**Goal**: Correct the hand-authored prose that documented the old lax/untyped behavior as intentional.
**Implementation Logic**:
`docs/cli.md`'s `umbod project` section currently states relative `--add`/`--reassign` paths are "never canonicalized — the target need not exist yet, or ever again" — that's now false; correct it to describe the new existence + `__threads__/` requirement, and add `E_NOTFOUND`/`E_ARGUMENT` rows to its Exit codes table. The `umbod discover` section's Exit-codes note self-flags "this check currently raises a bare anyhow error rather than a typed UmbodError... a real inconsistency" — close that note out now that `retype_discover_root_check.md` fixed it. Also check wherever `--directory`/`--project` are documented and add the new fail-fast exit-code behavior there, distinguishing the `init`/`doctor`/`project`/`discover` carve-out.
**Deliverables**: `docs/cli.md` §Projects, §discover, global-flags section (all hand-authored prose, no generated blocks touched here)
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): correct project/discover/global-flag prose to match the fixed behavior`

## Step 3: Full regression
**Goal**: Confirm the whole crate and doc surface are consistent before this campaign's final merge.
**Implementation Logic**:
Run the full test suite, the full e2e suite, and the doc-regen check together as the campaign's final gate.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo test && cargo run --example regen_docs -- --check && for f in tests/e2e/*.sh; do bash "$f" || exit 1; done` (expected: PASS)
**Commit**: `chore(cli): verify full suite and doc regen ahead of v0.9.1`
