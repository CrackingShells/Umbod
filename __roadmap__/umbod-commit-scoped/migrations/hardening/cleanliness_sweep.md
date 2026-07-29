# Cleanliness assertions across existing tests

**Goal**: Extend the cleanliness invariant to the commit-producing commands this campaign did not migrate, by adding one assertion to each of seven existing tests — no new test functions.
**Pre-conditions**:
- [ ] All four migrations merged; `cargo test` green
**Success Gates**:
- ⬜ Zero new `#[test]` functions added by this leaf
- ⬜ `priority`, `pause`, all four finish-cycle outcome branches, the `commit_format` end-to-end flow, and the post-finish-cycle gated-command path each assert cleanliness
- ⬜ `cargo test` ≥923 passed / 0 failed, and the pass SET is unchanged apart from the strengthened tests
**References**: [R01 Test Definition](../../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — the strengthened-in-place rows of the test matrix

## Step 1: Add one assertion per existing test
**Goal**: Pin the already-correct single-path live-index shape and the merge-back path, so a future refactor cannot regress them silently.
**Implementation Logic**:
Only two of the suite's tests asserted repository cleanliness before this campaign, both in `cmd_begin_cycle.rs`. That is why the bug shipped: "a commit landed" assertions — HEAD moved, message shape, tree contents — cannot detect a stale index. This leaf closes the gap for the commands left un-migrated, so their correctness is enforced rather than incidental.

`state_change.rs` (pause/resume/reopen/close) and `priority.rs` use the live on-disk index but stage exactly one path (`STATUS.md`), and were verified clean empirically. They are NOT migrated — but they must be pinned, because a later change to their shared shape would otherwise reintroduce the bug class unnoticed. Add `assert_repo_clean_untracked` to `cmd_priority.rs:98` `cmd_priority_normal_to_high_writes_status_and_commits` and `cmd_state_transitions.rs:283` `cmd_state_transitions_commit_lands_on_main_branch`; the stricter form is valid for both because `arrange_topic` runs production `run_init`, which plants the `.umbod/` ignore rule.

The highest-value additions are the four finish-cycle outcome siblings at `cmd_finish_cycle.rs:816/847/874/897`, which today assert only that `main` advanced and the merge commit has two parents. These exercise the merge-back path (`merge_no_ff`) — structurally the most intricate commit path in the crate, where the index is reconciled by a `checkout_head` relying on `git2`'s `update_index` defaulting to true. Asserting cleanliness on all four catches a regression that works for `Open` but not `Escalated`. This fixture plants `.gitignore` via `write_gitignore`, so the untracked-inclusive form is valid.

`commit_format.rs:180` is the cheapest broad guard in the suite: it already drives `init → pause → resume → priority → begin-cycle → finish-cycle` in ONE repo. A single cleanliness call at the end covers every migrated and non-migrated command at once for near-zero fixture cost.

`cmd_pi_branch_alignment.rs:422` `gated_command_succeeds_immediately_after_finish_cycle` currently asserts only that the next gated command returns `Ok`. Assert cleanliness BEFORE that call, so the test distinguishes "the repository is genuinely clean" from "the gate happened not to trip" — two different facts that the existing assertion conflates, and the conflation is exactly what let this bug hide.
**Deliverables**: `skills/umbod/scripts/umbod/tests/cmd_priority.rs`, `tests/cmd_state_transitions.rs`, `tests/cmd_finish_cycle.rs`, `tests/commit_format.rs`, `tests/cmd_pi_branch_alignment.rs` — each gaining `mod common;` and one `assert_repo_clean_*` call in the named existing test, with local duplicated fixtures replaced by the shared ones.
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `test(umbod-cleanliness): assert repository cleanliness after every commit-producing command`
