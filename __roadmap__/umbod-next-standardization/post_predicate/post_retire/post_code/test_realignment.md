# Test realignment

**Goal**: Align the test suite to the wake-free world and add coverage for ack-gated selection + the `next → begin-cycle` flow.
**Pre-conditions**:
- [ ] `fsm_and_blocked_cleanup` + `derive_blocked_display` merged
**Success Gates**:
- ⬜ full `cargo test --release` green [run]
- ⬜ new tests: `needs-pi-review` excluded until `ack`; open-hard-Q topic excluded; `next → begin-cycle → finish-cycle` happy path [run]
- ⬜ no test references `run_wake_to` or `auto_flip` [static]
**References**: [R01 §1e Test realignment](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — files to re-home and new coverage

## Step 1: Re-home / remove wake + auto_flip tests
**Goal**: Excise doomed tests; preserve the survivors.
**Implementation Logic**:
Delete the wake tests in `tests/cmd_wake_diff.rs`; re-home its `diff` tests into a new `tests/cmd_diff.rs`. Split `tests/auto_flip.rs`: drop the `auto_flip`-rule tests; re-home the `classify_signal` / `is_resolution_shaped-independent` / stall-counter tests into `tests/signal_classify.rs`. Drop `"wake"` from the verb list in `tests/help_smoke.rs:73`. Rewrite the `AutoFlipEvent`-based blocked assertions in `tests/cmd_ask.rs` as derived-blocked / selection-exclusion checks.
**Deliverables**: `tests/cmd_diff.rs` (new), `tests/signal_classify.rs` (new), `tests/cmd_wake_diff.rs` + `tests/auto_flip.rs` (deleted), `tests/help_smoke.rs`, `tests/cmd_ask.rs`.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release && ! grep -rq 'run_wake_to\|auto_flip' tests` (expected: PASS)
**Commit**: `test(umbod): re-home diff/signal tests, drop wake/auto_flip tests`

## Step 2: Add ack-gated selection + flow coverage
**Goal**: Lock the new semantics with tests.
**Implementation Logic**:
Add tests: (a) a `needs-pi-review` topic with resolution-shaped PI edits is excluded by `select_next_topic` / `umbod next` until `umbod ack` makes it `pi-reviewed`; (b) an eligible topic with an open hard question is excluded; (c) an end-to-end `next → begin-cycle → finish-cycle` happy path in a temp git repo.
**Deliverables**: `tests/selection_semantics.rs` (ack-gating + hard-Q exclusion), `tests/cmd_next_begin_flow.rs` (end-to-end).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release selection_semantics cmd_next_begin_flow` (expected: PASS)
**Commit**: `test(umbod): cover ack-gated selection and next → begin-cycle flow`
