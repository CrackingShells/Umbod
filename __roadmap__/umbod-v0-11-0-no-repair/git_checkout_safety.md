# Git Checkout Safety

**Goal**: The begin-cycle sync never discards uncommitted tracked edits, and no umbod command moves or checks out a branch that is checked out in another worktree.
**Pre-conditions**:
- [ ] Task branch cut from the integration tip after the coordinator pre-step; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign README Gotchas read in full — decision (4): finish-cycle refuses up front, before any write
**Success Gates**:
- ⬜ `merge_no_ff` with HEAD on `into` and a dirty tracked tree returns an error, leaves the file bytes and the `into` ref unchanged (FF and merge-commit arms)
- ⬜ `merge_no_ff_into_branch_not_checked_out` (`tests/git_ops_merge_no_ff.rs:325`) still passes unchanged
- ⬜ finish-cycle run from a linked worktree while the PI branch is checked out in the primary exits 7 naming the primary's path; no HANDOFF/ARTIFACTS written, PI ref and topic ref unmoved
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes
**References**: `src/git_ops.rs:1275` `merge_no_ff` (FF arm `:1311-1342`, merge arm `:1416-1424`), `:165` `CheckoutBlock`, `:204` `checkout_branch` (no-op short-circuit `:214-216`), dirty checks `:137-146,:218-226`; `src/commands/llm/finish_cycle.rs:735` merge-back, `:837` realign, `:857-866` `CheckoutBlock` match; `src/commands/llm/begin_cycle.rs:187-230` sync

## Step 1: Write the failing checkout-safety tests
**Goal**: Pin clobbering and cross-worktree moves before fixing them.
**Implementation Logic**:
In `tests/git_ops_merge_no_ff.rs` (no sibling edits it) add dirty-tree cases for both `head_on_into` arms: expect `Err`, tracked file bytes preserved, `into` ref unmoved. New file `tests/checkout_safety.rs`: (a) begin-cycle with HEAD already on `topic/<slug>`, `main` ahead, a dirty tracked file → `E_REFUSED`, edit intact; (b) linked worktree via `git2::Repository::worktree` (or `git worktree add`, guarded by `common::git_cli_available()`): worker in the linked worktree on `topic/<slug>` with an authored WORKLOG, primary on `main` → `finish-cycle` returns `E_REFUSED` whose message contains the primary worktree path; no HANDOFF.md/ARTIFACTS.md created; `refs/heads/main` and the topic ref unchanged; (c) the same from the primary side: `checkout_branch` to a branch checked out in a linked worktree is blocked.
**Deliverables**: `tests/git_ops_merge_no_ff.rs` — `merge_no_ff_ff_refuses_dirty_tracked_tree`, `merge_no_ff_merge_refuses_dirty_tracked_tree`; `tests/checkout_safety.rs` — `begin_cycle_sync_refuses_dirty_tracked_tree`, `finish_cycle_refuses_pi_branch_checked_out_elsewhere`, `checkout_refuses_branch_checked_out_in_linked_worktree`
**Consistency Checks**: `cargo test --test git_ops_merge_no_ff --test checkout_safety` (expected: FAIL)
**Commit**: `test(git-ops): pin dirty-tree and cross-worktree checkout refusals`

## Step 2: Safe checkout in the head-on-into arms
**Goal**: Check out the new tree safely before moving the ref; refuse on a dirty tracked tree.
**Implementation Logic**:
Extract `pub(crate) fn tracked_tree_is_dirty(repo: &Repository) -> Result<bool>` from the duplicated blocks at `:137-146` and `:218-226` (`include_untracked(false)`, `include_ignored(false)`) and use it there. In `merge_no_ff`, only when HEAD is on `into` and the result is not `NoOp`: refuse via outer `Err(UmbodError::Refused(..))` (fact text: the dirty paths) BEFORE `set_target`; otherwise check out the new tree with `CheckoutBuilder::safe()` while HEAD still points at the old tip, then `set_target`. Never touch HEAD or the worktree when `into` is not HEAD. Fix the false comment at `:1328-1331`.
**Deliverables**: `src/git_ops.rs` — `tracked_tree_is_dirty`, both `merge_no_ff` head-on-into arms using safe checkout before `set_target`
**Consistency Checks**: `cargo test --test git_ops_merge_no_ff` (expected: PASS); `cargo test --test cmd_begin_cycle --test cmd_finish_cycle` (expected: PASS)
**Commit**: `fix(git-ops): never discard tracked edits in the cycle sync`

## Step 3: Refuse branches checked out in another worktree
**Goal**: Detect a branch checked out elsewhere and refuse before any write.
**Implementation Logic**:
Add `pub(crate) fn branch_checked_out_elsewhere(repo: &Repository, branch: &str) -> Result<Option<PathBuf>>`: resolve the common git dir (for a linked worktree `repo.path()` is `<common>/worktrees/<name>/`), read the primary `HEAD` and each `<common>/worktrees/*/HEAD`, skip the current repo, return the worktree path whose HEAD is `refs/heads/<branch>`. Add `CheckoutBlock::CheckedOutElsewhere { path: PathBuf }` and update BOTH exhaustive match sites (`git_ops.rs:279-293`, `finish_cycle.rs:857-866`) in this commit. Call it in `checkout_branch` (before the no-op short-circuit matters), in `merge_no_ff` for `into` when HEAD is not on it, and as a preflight at the top of `run_finish_cycle_as` for the PI branch, BEFORE `write_cycle_files`.
**Deliverables**: `src/git_ops.rs` — `branch_checked_out_elsewhere`, `CheckoutBlock::CheckedOutElsewhere`; `src/commands/llm/finish_cycle.rs` — PI-branch preflight, updated match arm
**Consistency Checks**: `cargo test --test checkout_safety` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(git-ops): refuse to move a branch checked out in another worktree`

## Step 4: Fact-only checkout messages and docs
**Goal**: The checkout/sync refusals state facts, and the docs list the new refusals.
**Implementation Logic**:
Reword `git_ops.rs:142` (`create_topic_branch` dirty-tree message: list the dirty paths, no "commit or stash"), `git_ops.rs:274-293` (`CheckoutBlock` doc and messages: "commit or stash, then re-run", "run `umbod init`") to facts (dirty paths; branch absent; branch checked out at `<path>`), the `run_begin_cycle_as` error doc `begin_cycle.rs:117-128` (no "run `umbod init`"), `begin_cycle.rs:216-229` (sync conflict: conflicting paths, no "resolve manually, then re-run"), and the realign warning in `finish_cycle.rs:837-897` (state where HEAD is and which branch it was expected on). Update docs/cli.md exit-code rows for begin-cycle and finish-cycle with the new `E_REFUSED` causes; regenerate.
**Deliverables**: `src/git_ops.rs` — fact-only `CheckoutBlock` texts; `src/commands/llm/begin_cycle.rs` — fact-only sync-conflict text; `src/commands/llm/finish_cycle.rs` — fact-only realign warning; `docs/cli.md` exit-code rows
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS); `! git grep -nE "commit or stash|then re-run|resolve manually|run \`git checkout" -- src/git_ops.rs src/commands/llm/begin_cycle.rs` (expected: PASS)
**Commit**: `fix(git-ops): state checkout refusals as facts`
