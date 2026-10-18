# Finish Cycle Transaction

**Goal**: A re-run of `finish-cycle` completes its own interrupted transaction (missing tag, pending merge-back), reports values read from disk, is a clean no-op on a finalized cycle, and increments the stall counter exactly once per closed cycle.
**Pre-conditions**:
- [ ] Level 1 merged; task branch cut from the integration tip; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] `cycles::cycle_seal` exists; campaign Gotchas and `hardening/README.md` Gotchas (fixture chaining rule) read in full
**Success Gates**:
- ⬜ After a tag-creation failure, a re-run of `finish-cycle` creates `cycle/<slug>/NNN` at the close commit, completes the merge-back, leaves `git status` clean, and HANDOFF/ARTIFACTS/WORKLOG byte-identical
- ⬜ A re-run whose `--outcome` differs from HANDOFF.md reports HANDOFF's outcome (view/JSON), and `tagged` reflects the tag lookup, not a constant
- ⬜ After a failure between the counter step and the close commit plus a successful retry, `read_stall_counter` is 1
- ⬜ LEVEL-1 VERIFIER F1 (repro `scratchpad/verify_l1/a2c.sh`, `a2d.sh`, `a9.sh`): on a finalized-but-untagged cycle (tagless clone, or tag deleted; topic `on-milestones` so it stays `active`), `finish-cycle --outcome open --next-decision second` leaves HANDOFF.md/ARTIFACTS.md/WORKLOG.md byte- and mode-identical, never relaxes WORKLOG to 0666, never force-checks-out STATUS.md (an uncommitted PI edit of STATUS.md survives), never calls `write_cycle_files` — it only completes tag + merge-back or refuses with facts
- ⬜ `finish_cycle_does_not_reclaim_tagged_cycle` (`tests/cmd_finish_cycle.rs:1510`) still passes; a re-run on a tagged finalized cycle exits 0 and says the cycle is already finalized
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes
**References**: `src/commands/llm/finish_cycle.rs` — `run_finish_cycle_as` `:194-477`, re-run guard `:255`, `re_run_safety_engaged` `:477`, `pre_tag_orphan_engaged` `:518`, lock `:317`, counter `:380-405`, close commit `:424`, tag `:431`, `resume_merge_back_after_conflict` `:681-715` (hardcoded `tagged: true` at `:713`), `update_stall_counter` `:1109`; `src/state.rs:699,722` counter I/O; R02 `faults/s1_1d_recoveries.sh`, `faults/s13d_manual_recovery.sh`

## Step 1: Pin completion, phantom and counter behaviour
**Goal**: Red tests for the three transaction defects.
**Implementation Logic**:
New file `tests/finish_transaction.rs` (fixtures copied file-locally from `tests/cmd_finish_cycle.rs`; topics use `review_cadence: on-milestones` or `ack` between cycles per the fixture chaining rule). (a) Tag failure: before finish-cycle, create a ref that D/F-conflicts with the tag (`refs/tags/cycle/<slug>` as a ref, so `cycle/<slug>/000` cannot be created); finish fails after the close commit; delete the blocking ref; re-run → assertions of Success Gate 1. (b) Outcome from disk: re-run with a different `--outcome` → reported outcome equals HANDOFF's. (c) Phantom: re-run after a fully successful finish → Ok, output contains `already finalized`. (d) Counter: create `.git/index.lock` so the close commit fails after the counter step; remove it; retry → counter 1; with `stall_threshold: 2` the topic is not flipped to `stalled`.
**Deliverables**: `tests/finish_transaction.rs` — `finish_rerun_completes_missing_tag`, `finish_rerun_reports_outcome_from_handoff`, `finish_rerun_on_finalized_cycle_is_noop`, `finish_retry_increments_stall_counter_once`
**Consistency Checks**: `cargo test --test finish_transaction` (expected: FAIL)
**Commit**: `test(finish-cycle): pin re-run completion and counter idempotency`

## Step 2: Complete the interrupted transaction under the lock
**Goal**: Branch on `cycle_seal` after acquiring the cycle lock and finish what the first run started.
**Implementation Logic**:
In `run_finish_cycle_as`, after `acquire_cycle_lock` (`:317`) and before the pre-tag reclaim branch, compute `cycles::cycle_seal` for the latest cycle. `Finalized { tagged: false, close_commit: Some(oid) }` → unless `args.no_tag`, `git_ops::tag_cycle(repo, slug, n, oid)`; then run the merge-back path; report outcome/state from HANDOFF.md and STATUS.md and `tagged` from a tag lookup. `Finalized { tagged: true, .. }` → existing `resume_merge_back_after_conflict` path, with `tagged`/outcome/state read from disk (remove the `:713` hardcode); when there is nothing left to merge, return Ok with an "already finalized" view. `Finalized { close_commit: None, .. }` and `CommittedUnsealed` → `UmbodError::Refused` with facts only. Move the existing tag-only re-run guard (`:255`) under the lock so both paths are serialized. The seal branch MUST run before `reclaim_pre_tag_orphan` (today `:295`) and before `write_cycle_files`; `reclaim_pre_tag_orphan` (WORKLOG mode relax, STATUS force checkout) may only ever run on an `Open` cycle. Also reword the internal "crash-recovery" docs at `finish_cycle.rs:127` (`no_tag` field) and `commands/llm/mod.rs:69` (shim doc). If acquiring the lock earlier changes an existing test's expectations, report it.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — seal-driven re-run branch in `run_finish_cycle_as`, disk-derived values in `resume_merge_back_after_conflict`, "already finalized" result
**Consistency Checks**: `cargo test --test finish_transaction -- finish_rerun_completes_missing_tag finish_rerun_reports_outcome_from_handoff finish_rerun_on_finalized_cycle_is_noop` (expected: PASS); `cargo test --test cmd_finish_cycle` (expected: PASS)
**Commit**: `fix(finish-cycle): complete an interrupted finish on re-run`

## Step 3: Persist the stall counter only once the cycle is closed
**Goal**: A failed-then-retried finish counts once.
**Implementation Logic**:
Split `update_stall_counter` (`:1109`) into a pure `fn next_stall_counter(topic_root, outcome, signal) -> Result<u32>` (reads, never writes) used for the stalled decision at `:389-405`, and call `state::write_stall_counter` only after `tag_cycle` succeeds (or after the close commit when `--no-tag`). The re-run completion path from Step 2 must persist the counter value implied by HANDOFF if the first run never persisted it — decide how that is detected (e.g. the counter file is written in the same step as the tag) and document it in the code; report if no sound rule exists.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — `next_stall_counter`, post-tag `write_stall_counter` call
**Consistency Checks**: `cargo test --test finish_transaction` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(finish-cycle): persist the stall counter after the cycle is sealed`

## Step 4: Fact-only messages and docs
**Goal**: finish-cycle's refusals state facts; docs describe re-run completion.
**Implementation Logic**:
Reword `:227` ("run `umbod begin-cycle` first" → no cycle directory exists for the topic), `:799` (merge-back conflict: conflicting paths and both commit OIDs, no "resolve manually then re-run"), the L3 gate `:1019-1029` (list the untraced paths; drop "commit them before finish-cycle"). Update docs/cli.md finish-cycle section (re-run semantics, "already finalized"), `skills/umbod/references/git-discipline.md:185-228`, `skills/umbod/references/cycle-protocol.md:205-225`; regenerate.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — reworded messages; `docs/cli.md` finish-cycle section; `skills/umbod/references/git-discipline.md`; `skills/umbod/references/cycle-protocol.md` §7
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS); `! git grep -nE "commit them before|then re-run|begin-cycle\` first" -- src/commands/llm/finish_cycle.rs` (expected: PASS)
**Commit**: `docs(finish-cycle): document re-run completion and fact-only refusals`
