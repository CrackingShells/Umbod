# Regression suite for HEAD realignment

**Goal**: Pin HEAD's post-`finish-cycle` position with deterministic tests, and close the pre-existing gap where nothing exercised `merge_no_ff` against a branch that is not checked out.
**Pre-conditions**:
- [ ] `finish_cycle_step` merged: `finish-cycle` realigns HEAD
**Success Gates**:
- ⬜ `cargo test` green with no test removed or weakened
- ⬜ Net-new tests cover: the not-currently-checked-out merge shape, `checkout_branch`'s four outcomes, HEAD position after `finish-cycle` for both the default and a configured PI branch, and a gated PI command succeeding straight after a cycle
- ⬜ Reverting the realignment block makes at least one net-new test fail
**References**: [R01 Evidence](../../../../__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md) — the enumerated coverage gaps this leaf closes

## Step 1: Unit-test the primitive and the not-checked-out merge shape
**Goal**: Cover the two `git_ops` behaviours nothing currently touches.
**Implementation Logic**:
`skills/umbod/scripts/umbod/tests/git_ops_merge_no_ff.rs` has four tests and every one of them checks out `into_branch` before merging, so the branch that `merge_no_ff` guards twice with `let head_on_into = … == Some(into_branch)` (`src/git_ops.rs:836-853` and `:926-940`) — HEAD elsewhere — has never been exercised. That is exactly finish-cycle's shape. Add a test that stays on `topic/foo` and merges `topic/foo` into `main`, asserting the merge commit lands on `main` while `repo.head().shorthand()` is still `topic/foo`. This pins the library contract that the realignment depends on, independently of finish-cycle.

Then unit-test `checkout_branch` directly: the no-op case (already on the branch), the happy case (HEAD actually moves), `CheckoutBlock::DirtyTree` on an uncommitted tracked modification, and `CheckoutBlock::BranchMissing` on an absent branch. Reuse the file's existing fixtures — `init_repo_with_main` (`:14`), `checkout_branch` (`:53`), `commit_file` (`:69`) — and the inline `git2::Signature::now("umbod-test", "umbod-test@invalid.local")` idiom. Rename the local fixture if it now collides with the production symbol.
**Deliverables**: `skills/umbod/scripts/umbod/tests/git_ops_merge_no_ff.rs` — a `merge_no_ff` test for the into-branch-not-checked-out shape asserting HEAD is unmoved; `checkout_branch` tests for the no-op, happy, `DirtyTree`, and `BranchMissing` outcomes.
**Consistency Checks**: `cargo test --test git_ops_merge_no_ff` (expected: PASS)
**Commit**: `test(umbod-git-ops): cover merging into an unchecked-out branch and the generic checkout`

## Step 2: Pin HEAD's position after `finish-cycle`
**Goal**: Make the behaviour change itself regression-proof under both branch configurations.
**Implementation Logic**:
`skills/umbod/scripts/umbod/tests/cmd_finish_cycle.rs` asserts the merge landed by raw ref lookup and never reads HEAD — `finish_cycle_merges_open_outcome_to_main` (`:815`) is consistent with HEAD staying on topic. Add HEAD assertions following the established idiom at `tests/cmd_begin_cycle.rs:319-350` (`cmd_begin_cycle_auto_checks_out_topic_branch`): capture the shorthand before, run the command, assert the shorthand after.

Two cases. The default: `init_repo_with_main_commit` + `scaffold_topic_in_main` + `checkout_topic_branch` + `run_begin_cycle` + `author_worklog` + `run_finish_cycle`, then assert HEAD is `main`. The configured case: model it on `finish_cycle_merges_back_to_configured_branch` (`:1113`), which sets `umbod.pi.branch = dev` via `repo.config().set_str`, and assert HEAD is `dev`. Use the generic `branch_tip` helper (`:1090`) rather than `main_tip` (`:761`) so the configured case reads honestly.

Both tests must fail if the realignment block is reverted — that is the point of the leaf, so state it in the test doc comments.
**Deliverables**: `skills/umbod/scripts/umbod/tests/cmd_finish_cycle.rs` — two net-new tests asserting `repo.head().shorthand()` after `run_finish_cycle`, one for the default `main` and one for a configured `dev`.
**Consistency Checks**: `cargo test --test cmd_finish_cycle` (expected: PASS)
**Commit**: `test(umbod-finish-cycle): pin HEAD on the PI working branch after a closed cycle`

## Step 3: End-to-end — the next PI command succeeds
**Goal**: Test the friction the report actually described, not just its mechanism.
**Implementation Logic**:
`skills/umbod/scripts/umbod/tests/cmd_pi_branch_alignment.rs` owns eight tests that assert gated PI commands are *refused* off the PI branch, via `assert_refused_on_main` (`:124`). Add the inverse: drive a full `begin-cycle` → `finish-cycle` cycle, then invoke a gated PI command and assert it returns `Ok` — no intervening `git checkout`, no refusal. That is the user-visible bug closing, expressed as a test.

Reuse this file's fixtures (`setup_topic_on_branch` at `:93` with its `git_cli_available` skip gate, `set_pi_branch` at `:216`, `create_and_checkout_branch` at `:225`). Pick a gated command whose preconditions a freshly closed cycle satisfies, and if the natural choice needs extra setup, prefer the cheapest gated command over contorting the fixture.
**Deliverables**: `skills/umbod/scripts/umbod/tests/cmd_pi_branch_alignment.rs` — a net-new test running a full cycle then asserting a gated PI command succeeds without a manual checkout.
**Consistency Checks**: `cargo test --test cmd_pi_branch_alignment && cargo test` (expected: PASS)
**Commit**: `test(umbod-cli): assert a gated PI command succeeds straight after finish-cycle`
