# Cycle merge pair (begin-cycle sync + finish-cycle merge-back)

**Goal**: Extract the existing `--no-ff` merge logic from `wkas close` into a shared `git_ops::merge_no_ff` helper, wire it into `begin-cycle` for `main → topic/<slug>` sync, and into `finish-cycle` for `topic/<slug> → main` merge-back including the refuse-on-conflict path and re-run safety. All five steps own `git_ops.rs`, `commands/pi/close.rs`, `commands/llm/begin_cycle.rs`, `commands/llm/finish_cycle.rs`, the related test files, `docs/cli.md` begin/finish sections, and `references/git-discipline.md` as one author.
**Pre-conditions**:
- [ ] `hook_redesign` is `done` — the hook accepts mid-cycle commits and validates the new check set
- [ ] `pi_branch_alignment` is `done` — `git_ops::assert_head_on_main` is the precedent for the shape of the new `merge_no_ff` helper
- [ ] `commands/pi/close.rs` reviewed for the existing `--no-ff` merge implementation to extract
- [ ] `cargo test --release` is green entering the leaf
**Success Gates**:
- ⬜ `git_ops::merge_no_ff` exists and is the single implementation used by `wkas close`, `wkas begin-cycle`, and `wkas finish-cycle`
- ⬜ An integration test demonstrates PI activity on `main` becomes visible on `topic/<slug>` after `wkas begin-cycle`
- ⬜ An integration test demonstrates every closed-cycle outcome (`open`, `proposed-resolution`, `blocked-on-questions`, `escalated`) merges to `main` via `--no-ff`
- ⬜ A conflict-injection test demonstrates `finish-cycle` exits `E_CONFLICT` and leaves the cycle tagged on topic, with `main` untouched, recoverable by manual PI merge + re-running `finish-cycle`
- ⬜ `cargo test --release` is green at the end of the leaf
- ⬜ `docs/cli.md` and `references/git-discipline.md` describe the symmetric sync pair
**References**: [R01 commands/pi/close.rs](../../../../../skills/working-async/scripts/wkas/src/commands/pi/close.rs) — reference `--no-ff` implementation to extract; [R02 commands/llm/begin_cycle.rs](../../../../../skills/working-async/scripts/wkas/src/commands/llm/begin_cycle.rs) — gains the main-sync step; [R03 commands/llm/finish_cycle.rs](../../../../../skills/working-async/scripts/wkas/src/commands/llm/finish_cycle.rs) — gains the merge-back step; [R04 git_ops.rs](../../../../../skills/working-async/scripts/wkas/src/git_ops.rs) — host of the shared helper; [R05 docs/cli.md begin-cycle + finish-cycle](../../../../../skills/working-async/scripts/wkas/docs/cli.md); [R06 references/git-discipline.md](../../../../../skills/working-async/references/git-discipline.md)

## Step 1: Extract merge_no_ff helper from close.rs into git_ops.rs

**Goal**: One implementation of `--no-ff` merge serving all three call sites; `wkas close` is refactored to use the helper as the first consumer.

**Implementation Logic**:
Read `commands/pi/close.rs` for its current merge logic. Extract into `git_ops::merge_no_ff(repo: &Repository, from_ref: &str, into_branch: &str, options: MergeOptions) -> Result<MergeOutcome>`. Define `MergeOutcome { FastForwarded, MergeCommitMade { oid }, NoOp, }` and `MergeOptions { ff_when_possible: bool, commit_message_template: Option<String> }`. The helper opens an index merge, runs the analysis, returns `Err(WkasError::Conflict { paths: Vec<PathBuf> })` on conflicts (no automatic resolution). Refactor `close.rs::run_close` to call the helper. Add unit tests for the helper covering ff, merge-commit, no-op, and conflict cases.

**Deliverables**: `src/git_ops.rs` (new fn `merge_no_ff`, new enum `MergeOutcome`, new struct `MergeOptions`); `src/commands/pi/close.rs` (refactored to call the helper, no behavior change); `tests/git_ops_merge_no_ff.rs` (new file — unit tests `merge_no_ff_ff_only`, `merge_no_ff_makes_merge_commit`, `merge_no_ff_noop_when_already_merged`, `merge_no_ff_conflict_returns_paths`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test git_ops_merge_no_ff 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `refactor(wkas): extract merge_no_ff helper into git_ops`

## Step 2: Wire begin-cycle main-sync

**Goal**: After `begin-cycle` asserts HEAD is on `topic/<slug>` and before any cycle-dir mutation, merge `main` into the topic branch so PI activity that landed on `main` since the last cycle is visible to the worker.

**Implementation Logic**:
In `commands/llm/begin_cycle.rs::run_begin_cycle`, after `assert_head_on_topic_branch` and BEFORE the orphan probe and cycle-dir creation, call `merge_no_ff(repo, "main", current_topic_branch, MergeOptions { ff_when_possible: true, .. })`. Map `MergeOutcome::FastForwarded` and `MergeCommitMade` to a one-line stderr advisory; map `NoOp` to silent continuation; map `Err(Conflict { paths })` to early-return `WkasError::Conflict` with diagnostic `begin-cycle: main has diverged from topic/<slug> in conflicting ways on <paths> — resolve manually, then re-run`. Add three integration tests: `begin_cycle_propagates_main_pi_activity_to_topic`, `begin_cycle_is_noop_when_main_unchanged`, `begin_cycle_refuses_on_merge_conflict`.

**Deliverables**: `src/commands/llm/begin_cycle.rs::run_begin_cycle` (new sync step inserted at documented position); `tests/cmd_begin_cycle.rs` or new `tests/cmd_begin_cycle_sync.rs` (three new test fns).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release begin_cycle 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): begin-cycle merges main into topic before opening`

## Step 3: Wire finish-cycle merge-back with refuse-on-conflict and re-run safety

**Goal**: After `finish-cycle`'s close commit + tag, merge `topic/<slug>` into `main` via `--no-ff`. On conflict, refuse cleanly and leave the cycle in a state that re-running `finish-cycle` (after manual PI resolution) completes the merge without duplicating the tag.

**Implementation Logic**:
In `commands/llm/finish_cycle.rs::run_finish_cycle`, at the END of the handler (after the `cycle/<slug>/NNN` tag is stamped and before returning success): (1) call `merge_no_ff(repo, current_topic_branch, "main", MergeOptions { ff_when_possible: false /* always create merge commit */, .. })`; (2) on `MergeCommitMade` return success with stderr advisory naming the merge commit hash; (3) on `NoOp` return success silently; (4) on `Err(Conflict { paths })` return `WkasError::Conflict` with diagnostic `finish-cycle: merge of topic/<slug> into main conflicts on <paths>; close commit + tag remain on topic. Resolve on main manually, then re-run finish-cycle to complete the merge`. Add re-run safety: at the TOP of `run_finish_cycle`, before the L3 gate, detect that the close commit for cycle-NNN and its tag already exist; if so, skip the L3 gate, close commit, and tag steps, and jump directly to the merge-back attempt. Add five integration tests in `tests/cmd_finish_cycle.rs`: `finish_cycle_merges_open_outcome_to_main`, `finish_cycle_merges_proposed_resolution_to_main`, `finish_cycle_merges_escalated_to_main` (with `--escalation-reason`), `finish_cycle_merges_blocked_on_questions_to_main`, `finish_cycle_refuses_on_merge_conflict_and_preserves_topic_state`. Add one re-run safety test: `finish_cycle_resumes_merge_after_pi_resolves_conflict`.

**Deliverables**: `src/commands/llm/finish_cycle.rs::run_finish_cycle` (new terminal merge step + re-run-detection branch at handler top); `tests/cmd_finish_cycle.rs` (six new test fns named above).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test cmd_finish_cycle merge 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): finish-cycle merges topic back to main with --no-ff`

## Step 4: Document the symmetric cycle-boundary sync

**Goal**: Make the new merge step on both ends discoverable from the documentation surfaces.

**Implementation Logic**:
In `docs/cli.md` under `wkas begin-cycle` Behavior, add a paragraph describing the main-into-topic merge as a precondition that runs after `assert_head_on_topic_branch` and before the orphan probe. Add Exit code `3 (E_CONFLICT)` with the diagnostic shape. Under `wkas finish-cycle` Behavior, add a paragraph describing the merge-back step that runs after the tag, the four outcome families that all merge, and the re-run semantic. Add Exit code `3 (E_CONFLICT)` for the conflict refuse. In `references/git-discipline.md`, add a paragraph on cycle-boundary sync: cycles synchronize at their boundaries — `begin-cycle` pulls main, `finish-cycle` merges back, every closed outcome propagates.

**Deliverables**: `docs/cli.md` (begin-cycle + finish-cycle sections amended); `references/git-discipline.md` (new paragraph on cycle-boundary sync).
**Consistency Checks**: `grep -c "main into topic" skills/working-async/scripts/wkas/docs/cli.md skills/working-async/references/git-discipline.md && grep -c "topic back to main" skills/working-async/scripts/wkas/docs/cli.md skills/working-async/references/git-discipline.md` (expected: PASS)
**Commit**: `docs(working-async): document the cycle-boundary main ⇄ topic sync`

## Step 5: Full regression sweep

**Goal**: Confirm `cargo test --release` is green; fix any test fixture that quietly assumed cycles never propagated to main between cycles.

**Implementation Logic**:
Run the full `cargo test --release` suite. Investigate failures rooted in the assumption that `main` lags topic by an entire topic lifetime (any fixture that diff'd `main..topic/<slug>` to count cycle artifacts, for instance). Adjust fixtures to the new model where every closed cycle is also on `main`.

**Deliverables**: Any test-fixture adjustments — typically zero to a handful, scattered across test files that exercise close-style flows. If zero, the sweep is recorded by the chore commit alone.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `chore(wkas): post-cycle-merge-pair regression sweep`
