# Test realignment

**Goal**: Align the test suite to the wake-free world and add coverage for ack-gated selection + the `next → begin-cycle` flow.
**Pre-conditions**:
- [ ] `fsm_and_blocked_cleanup` + `derive_blocked_display` merged
**Success Gates**:
- ⬜ full `cargo test --release` green [run]
- ⬜ new tests: `needs-pi-review` excluded until `ack`; open-hard-Q topic excluded; `next → begin-cycle → finish-cycle` happy path [run]
- ⬜ no test references `run_wake_to` or `auto_flip` [static]
**References**: [R01 §1e Test realignment](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — files to re-home and new coverage

## Step 1: Restore coverage of surviving behavior dropped by the L2 trims
**Goal**: Re-add unit coverage that the wake/auto_flip deletion removed for code that still exists.
**Implementation Logic**:
NOTE: L2 already deleted `tests/auto_flip.rs` and the wake tests in `tests/cmd_wake_diff.rs`, trimmed `tests/cmd_ask.rs` (auto_flip-dependent cases) and `tests/help_smoke.rs` (dropped `wake`), and added `tests/cmd_dashboard.rs`. Do NOT re-delete those. This step restores the category-(b) coverage the L2 verifier flagged (behavior that SURVIVES): (1) direct `state::classify_signal` branch tests — one assertion per `SignalClass` variant (`QuestionAnswered`, `IntentRevised`, `InboxReCycle`, `Ambient`, `None`) plus an `is_resolution_shaped` predicate test; originals are recoverable from git history at `tests/auto_flip.rs` in commit `cebeb82`'s parent. (2) `selection::topic_eligibility` tests for "active/pi-reviewed with only a SOFT open question stays eligible" and "legacy no-priority question is treated as hard and excludes". Optionally rename the trimmed `tests/cmd_wake_diff.rs` → `tests/cmd_diff.rs`.
**Deliverables**: `tests/signal_classify.rs` (new: `classify_signal` per-variant + `is_resolution_shaped`); eligibility unit tests added to `src/selection.rs` (`topic_eligibility_soft_only_is_eligible`, `topic_eligibility_legacy_no_priority_is_excluded`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release signal_classify` (expected: PASS)
**Commit**: `test(umbod): restore classify_signal and eligibility unit coverage`

## Step 2: Add ack-gated selection + flow coverage
**Goal**: Lock the new semantics with tests.
**Implementation Logic**:
Add tests: (a) a `needs-pi-review` topic with resolution-shaped PI edits is excluded by `select_next_topic` / `umbod next` until `umbod ack` makes it `pi-reviewed`; (b) an eligible topic with an open hard question is excluded; (c) an end-to-end `next → begin-cycle → finish-cycle` happy path in a temp git repo.
**Deliverables**: `tests/selection_semantics.rs` (ack-gating + hard-Q exclusion), `tests/cmd_next_begin_flow.rs` (end-to-end).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release -- selection_semantics cmd_next_begin_flow` (expected: PASS)
**Commit**: `test(umbod): cover ack-gated selection and next → begin-cycle flow`
