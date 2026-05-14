# Hook redesign (orphan removal, immutability staging, INTENT protection)

**Goal**: Reshape the pre-commit hook from a phase gate ("is the project finalized?") into a shape gate ("does this commit respect the role-scoped write surface?"): drop the orphan-cycle check from the hook (relocate as a `wake` advisory), add a staging-time tagged-cycle immutability check, and add INTENT.md write protection on topic branches. All five steps own `validate.rs`, `ux/error.rs`, `tests/precommit_e2e.rs`, `wake.rs`, `docs/cli.md`, and `references/folder-spec.md` as one author so no sibling-depth leaf can race on these files.
**Pre-conditions**:
- [ ] `pi_branch_alignment` is `done` — `git_ops::assert_head_on_main` exists and PI commits already require `main`
- [ ] `validate.rs::check_orphan_cycles` (lines 217-238), `cycles.rs::detect_orphan_cycle` (lines 315-326), and `check_cycle_immutability` (lines 256-295) reviewed
- [ ] `begin_cycle.rs` orphan refusal path already present and unchanged by this leaf
- [ ] `cargo test --release` is green entering the leaf
**Success Gates**:
- ⬜ A new test demonstrates a mid-cycle `git commit` on `topic/<slug>` succeeds through the real installed hook (was failing)
- ⬜ A new test demonstrates staging a modification (or addition) under a tagged `cycle/<slug>/NNN` dir rejects at commit time with a diagnostic naming the path
- ⬜ A new test demonstrates staging an INTENT.md modification on `topic/<slug>` rejects with a diagnostic naming the rule
- ⬜ The previously-passing `tests/precommit_e2e.rs::orphan_cycle_dir_blocks_commit` is reworked (or replaced) so the false invariant it encoded is gone
- ⬜ `wkas wake` prints a one-line advisory when an orphan cycle dir is detected
- ⬜ `cargo test --release` is green at the end of the leaf
- ⬜ `docs/cli.md` and `references/folder-spec.md` describe the new checks
**References**: [R01 validate.rs](../../../../skills/working-async/scripts/wkas/src/validate.rs) — six-check implementation; [R02 cycles.rs lines 315-326](../../../../skills/working-async/scripts/wkas/src/cycles.rs) — `detect_orphan_cycle` (kept, still used by begin-cycle); [R03 tests/precommit_e2e.rs](../../../../skills/working-async/scripts/wkas/tests/precommit_e2e.rs) — encodes the false invariant + lands new regressions; [R04 wake.rs](../../../../skills/working-async/scripts/wkas/src/commands/llm/wake.rs) — gains the advisory; [R05 honesty-contract.md](../../../../skills/working-async/references/honesty-contract.md) — L3 gate the hook must stop fighting

## Step 1: Drop orphan-cycle from the hook path; add wake advisory; revise the test that encoded the false invariant

**Goal**: Stop the hook from rejecting legitimate mid-cycle commits, in one coherent change that re-homes the predicate.

**Implementation Logic**:
In `src/validate.rs`, remove the call to `check_orphan_cycles` from the per-topic check loop run by the hook. Keep the predicate in `cycles.rs::detect_orphan_cycle` because `begin-cycle` already calls it for the refuse-on-orphan-without-resume path. Update the module comment in `validate.rs` (around the existing branch-alignment note at lines 23-28) to record the relocation. In `src/commands/llm/wake.rs`, add a helper that calls `detect_orphan_cycle` for each candidate topic and, when fired, appends a one-line advisory to `wake`'s output (`note: <slug> has an open cycle-NNN dir from a prior unsealed cycle; recover with begin-cycle --resume or --abort-prior`). Add the failing-then-passing test in `tests/precommit_e2e.rs::mid_cycle_commit_on_topic_branch_passes_through_hook`. Rename the existing `orphan_cycle_dir_blocks_commit` test to `orphan_cycle_dir_does_not_block_commit_on_topic` and flip its assertion; add a comment block explaining the policy change.

**Deliverables**: `src/validate.rs` (`check_orphan_cycles` removed from `validate_topic` invocation list; module comment updated); `src/commands/llm/wake.rs` (new helper `wake_orphan_advisory` and its call site within the ranking-output formatter); `tests/precommit_e2e.rs` (new test `mid_cycle_commit_on_topic_branch_passes_through_hook`; existing test renamed + flipped to `orphan_cycle_dir_does_not_block_commit_on_topic`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test precommit_e2e 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `fix(wkas): stop pre-commit hook from rejecting mid-cycle commits`

## Step 2: Add staging-time tagged-cycle immutability check

**Goal**: Reject any commit that stages a modification or addition under a tagged cycle dir, at commit time, naming the offending paths.

**Implementation Logic**:
In `src/validate.rs`, add `check_staged_paths_against_tagged_cycles` returning `Vec<Violation>` with a new `ViolationCode::TaggedCycleStaged`. The function: (1) enumerates tags via existing `list_cycle_tags`; (2) derives path prefixes `__threads__/<slug>/cycles/cycle-NNN/`; (3) opens `repo.index()` and iterates staged entries; (4) flags any staged path under one of the prefixes. Wire into `validate_topic` so the hook fires it. Keep the existing post-hoc `check_cycle_immutability` — the new check is additive (catches at staging time; the existing one catches direct-disk tampering between commits). Add the violation-rendering arm in `src/ux/error.rs` if the variant introduces a new render path. Add two failing-then-passing tests `staging_modification_to_tagged_cycle_rejects` and `staging_new_file_under_tagged_cycle_rejects` in `tests/precommit_e2e.rs`.

**Deliverables**: `src/validate.rs` (new fn `check_staged_paths_against_tagged_cycles`, new variant `ViolationCode::TaggedCycleStaged`, wiring inside `validate_topic`); `src/ux/error.rs` (render arm if needed); `tests/precommit_e2e.rs` (two new test fns named above).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test precommit_e2e staging 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): reject staged paths under tagged cycle dirs at commit time`

## Step 3: Add INTENT.md write protection on topic branches

**Goal**: Reject commits on any `topic/<slug>` branch that stage a modification to `__threads__/<slug>/INTENT.md`.

**Implementation Logic**:
In `src/validate.rs`, add `check_intent_write_protection` with new `ViolationCode::IntentWriteOnTopic`. Function: (1) read current branch name; (2) early-return empty when not on `topic/*`; (3) scan staged index for paths matching `^__threads__/[^/]+/INTENT\.md$`; (4) emit a violation per match with message `INTENT.md is PI-write-only; mutate via wkas ack on main, or escalate via wkas ask`. Wire into `validate_topic`. Add the render arm in `src/ux/error.rs` if needed. Add three failing-then-passing tests in `tests/precommit_e2e.rs`: `staging_intent_modification_on_topic_branch_rejects`, `staging_intent_modification_on_main_passes`, `staging_other_topic_intent_from_topic_branch_rejects`.

**Deliverables**: `src/validate.rs` (new fn `check_intent_write_protection`, new variant `ViolationCode::IntentWriteOnTopic`, wiring inside `validate_topic`); `src/ux/error.rs` (render arm if needed); `tests/precommit_e2e.rs` (three new test fns named above).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test precommit_e2e intent 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): protect INTENT.md from worker writes on topic branches`

## Step 4: Document the redesigned hook surface

**Goal**: Update the documentation surfaces a PI or contributor would consult before reading source.

**Implementation Logic**:
In `docs/cli.md` under `wkas validate` Behavior, replace the current six-check enumeration with the new check set: schema + tagged-cycle staging + INTENT-write protection + (post-hoc) cycle immutability. Note that orphan-cycle is no longer enforced by the hook; recovery happens via `wkas begin-cycle --resume` or `wkas abort-cycle`. Under `wkas wake` Behavior, add a sentence on the new advisory line. In `references/folder-spec.md` §3 (PI files / INTENT role), reinforce that INTENT is PI-write-only and the hook enforces it on topic branches.

**Deliverables**: `docs/cli.md` (validate + wake sections updated); `references/folder-spec.md` §3 (one-sentence reinforcement).
**Consistency Checks**: `grep -c "INTENT.md is PI-write-only" skills/working-async/scripts/wkas/docs/cli.md skills/working-async/references/folder-spec.md && grep -c "orphan" skills/working-async/scripts/wkas/docs/cli.md` (expected: PASS)
**Commit**: `docs(working-async): describe the redesigned pre-commit hook`

## Step 5: Full regression sweep

**Goal**: Confirm no test outside the hook surface broke; clean up any fixture that depended on the old `check_orphan_cycles` blocking behavior.

**Implementation Logic**:
Run the full `cargo test --release` suite. Investigate any failure rooted in the old orphan-blocks-commit policy or in the new staging-time checks (tests that previously committed against tagged dirs, etc.). Adjust fixtures only where the test was implicitly relying on the now-changed behavior. If no adjustments are needed, this step records the sweep result via a chore commit referencing the run.

**Deliverables**: Any test-fixture line adjustments required (typically zero to two files). If zero, the sweep is recorded by re-running CI; the chore commit captures the post-sweep regression-clean state.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `chore(wkas): post-hook-redesign regression sweep`
