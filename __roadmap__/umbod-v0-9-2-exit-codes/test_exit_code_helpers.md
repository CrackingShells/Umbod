# Test Exit Code Helpers

**Goal**: Move the duplicated exit-code assertion helpers into `tests/common/` and add the two variants this campaign needs.
**Pre-conditions**:
- [ ] Baseline `cargo test --no-fail-fast` green on the branch point
- [ ] `expect_refused` is confirmed duplicated in `tests/cmd_state_transitions.rs:37` and `tests/worklog_inplace.rs:122`
**Success Gates**:
- ⬜ `cargo test --test cmd_state_transitions --test worklog_inplace` passes with both files using the shared helpers
- ⬜ Zero local `fn expect_refused` / `fn expect_not_found` definitions remain in `tests/*.rs`
- ⬜ `cargo test --no-fail-fast` green
**References**: [R01 §Evidence](../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the exit codes these helpers assert

## Step 1: Relocate the two existing helpers into `tests/common/`
**Goal**: One definition of each assertion, available to every test binary.
**Implementation Logic**:
`expect_refused` exists twice (`tests/cmd_state_transitions.rs:37`, `tests/worklog_inplace.rs:122`)
and `expect_not_found` once (`tests/cmd_state_transitions.rs:53`). Both downcast the `anyhow` chain via
`err.chain().find_map(|e| e.downcast_ref::<UmbodError>())`, assert the variant with `matches!`, and
assert `exit_code()`. Move them into a new `tests/common/exit_codes.rs`, re-export from
`tests/common/mod.rs` alongside the existing `pub use` block, and delete both local copies.
`tests/common/mod.rs` already carries `#![allow(dead_code)]` and `#![allow(unused_imports)]` with a
documented rationale: each `tests/*.rs` file is its own crate and pulls a fresh copy of the module, so
helpers unused by a given binary would otherwise warn. New helpers inherit that and need no extra
attributes.
Keep asserting BOTH the variant and the numeric `exit_code()`. The number is the contract; a variant
assertion alone would not catch a renumbering in `src/ux/error.rs`.
**Deliverables**: `tests/common/exit_codes.rs` — `expect_refused`, `expect_not_found`; `tests/common/mod.rs` — `pub mod exit_codes;` and its `pub use`; `tests/cmd_state_transitions.rs` and `tests/worklog_inplace.rs` with local copies removed
**Consistency Checks**: `cargo test --test cmd_state_transitions --test worklog_inplace` (expected: PASS)
**Commit**: `test(common): move exit-code assertions into the shared fixture module`

## Step 2: Add the two assertions this campaign introduces
**Goal**: Cover the `E_ARGUMENT` and `E_SCHEMA` paths the campaign newly makes reachable.
**Implementation Logic**:
Add `expect_invalid_argument` (asserting `UmbodError::InvalidArgument` and exit 8) and
`expect_schema_invalid` (asserting `UmbodError::SchemaInvalid` and exit 2), in the same shape as the
relocated pair. `expect_schema_invalid` is needed because the exhaustive `From<StatusError>` mapping
makes a malformed `STATUS.md` return `E_SCHEMA` where it previously returned `E_INTERNAL`.
Do NOT add an `expect_internal` helper. Asserting exit 15 would pin the fallback that this campaign is
removing, and every such assertion would have to be deleted as sites get fixed.
**Deliverables**: `tests/common/exit_codes.rs` — `expect_invalid_argument`, `expect_schema_invalid`, both re-exported from `tests/common/mod.rs`
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `test(common): add E_ARGUMENT and E_SCHEMA assertion helpers`
