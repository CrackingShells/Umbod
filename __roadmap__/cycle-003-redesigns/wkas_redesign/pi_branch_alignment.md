# PI branch-alignment enforcement

**Goal**: Confirm every PI-side `wkas` command enforces `HEAD on main` before mutating PI files; add the precondition wherever it is missing, with regression tests and docs.
**Pre-conditions**:
- [ ] `cargo test --release` is green on `main`
- [ ] `wkas` source under `skills/working-async/scripts/wkas/src/commands/pi/` reviewed for each subcommand (`init`, `ack`, `inbox`, `pause`, `resume`, `reopen`, `close`, `priority`, `repair`)
- [ ] No outstanding edits to `src/git_ops.rs` (this leaf adds a new helper there)
**Success Gates**:
- ⬜ For every mutating PI subcommand, an integration test exists that checks out `topic/<slug>` and asserts the command refuses with `E_REFUSED`
- ⬜ Every gap identified is closed with the shared helper
- ⬜ `cargo test --release` is green
- ⬜ `docs/cli.md` documents the precondition for each affected command
**References**: [R01 commands/pi/](../../../skills/working-async/scripts/wkas/src/commands/pi/) — directory of PI command handlers; [R02 begin_cycle.rs lines 276-299](../../../skills/working-async/scripts/wkas/src/commands/llm/begin_cycle.rs) — reference pattern for `assert_head_on_topic_branch` to mirror with `assert_head_on_main`; [R03 docs/cli.md](../../../skills/working-async/scripts/wkas/docs/cli.md) — PI lifecycle + PI signaling sections to amend

## Step 1: Add failing regression tests for every PI mutating command

**Goal**: Capture the branch-alignment expectation as executable tests; let `cargo test` flag the gaps explicitly.

**Implementation Logic**:
Create `skills/working-async/scripts/wkas/tests/cmd_pi_branch_alignment.rs`. For each PI mutating subcommand, write a test that: (a) scaffolds a temp repo with a topic via `wkas init`, (b) checks out `topic/<slug>`, (c) invokes the handler programmatically (in-process), (d) asserts the result is `Err(WkasError::Refused { .. })` and the error message names the expected branch. Tests should fail today against any command that does not yet have the precondition.

**Deliverables**: `skills/working-async/scripts/wkas/tests/cmd_pi_branch_alignment.rs` (new file — exports test functions `pi_ack_refuses_on_topic_branch`, `pi_inbox_refuses_on_topic_branch`, `pi_pause_refuses_on_topic_branch`, `pi_resume_refuses_on_topic_branch`, `pi_reopen_refuses_on_topic_branch`, `pi_close_refuses_on_topic_branch`, `pi_priority_refuses_on_topic_branch`, `pi_repair_refuses_on_topic_branch`, and helper `setup_topic_on_branch`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test cmd_pi_branch_alignment 2>&1 | grep -E "(FAILED|test result)"` (expected: FAIL)
**Commit**: `test(wkas): add PI branch-alignment regression tests`

## Step 2: Add the assert_head_on_main helper to git_ops.rs

**Goal**: Introduce a single shared helper so each PI command's adoption is a one-line change.

**Implementation Logic**:
Add `git_ops::assert_head_on_main(repo: &Repository) -> Result<()>` returning `WkasError::Refused` with diagnostic `wkas <subcommand> must run on main (current: <branch>)`. The helper accepts the standard repo handle wkas already uses; no new dependencies. Mirror the shape of the existing `assert_head_on_topic_branch` helper at `commands/llm/begin_cycle.rs:276-299` so the diagnostic style stays consistent. Add a doc-comment naming the policy.

**Deliverables**: `skills/working-async/scripts/wkas/src/git_ops.rs` (new function `assert_head_on_main` plus its doc-comment; no other changes).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo build --release 2>&1 | grep -E "warning|error" | head -5` (expected: PASS)
**Commit**: `feat(wkas): add assert_head_on_main helper`

## Step 3: Wire the precondition into every PI mutating handler that lacks it

**Goal**: Make each gap close in a single coherent commit; tests from step 1 flip from FAIL to PASS.

**Implementation Logic**:
For each PI mutating handler identified by the failing tests in step 1, add a call to `assert_head_on_main` as the first action of the handler (before any FSM check, before any I/O). Affected files in alphabetical order: `commands/pi/ack.rs::run_ack`, `commands/pi/close.rs::run_close`, `commands/pi/inbox.rs::run_inbox`, `commands/pi/pause.rs::run_pause`, `commands/pi/priority.rs::run_priority`, `commands/pi/reopen.rs::run_reopen`, `commands/pi/repair.rs::run_repair`, `commands/pi/resume.rs::run_resume`. (`init.rs` is excluded — `wkas init` is the bootstrap command and runs against an arbitrary cwd, not an existing topic.) Do not change handler return types; the existing `WkasError::Refused (exit 7)` taxonomy carries it.

**Deliverables**: `skills/working-async/scripts/wkas/src/commands/pi/ack.rs`, `close.rs`, `inbox.rs`, `pause.rs`, `priority.rs`, `reopen.rs`, `repair.rs`, `resume.rs` (one-line addition near top of each `run_*` function calling `assert_head_on_main(&repo)?`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test cmd_pi_branch_alignment 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `fix(wkas): enforce HEAD on main for PI mutating commands`

## Step 4: Document the precondition in cli.md

**Goal**: Surface the new precondition in the CLI reference so PI users see the requirement without reading source.

**Implementation Logic**:
In `skills/working-async/scripts/wkas/docs/cli.md`, for each affected PI subcommand under §4 PI lifecycle and §6 PI signaling, add to the **Exit codes** section a line `7 (E_REFUSED): invoked off main`. Add one sentence under each command's **Behavior** noting the main-branch requirement. Mirror the existing pattern for `begin-cycle`'s `topic/<slug>` precondition. Touch only the eight subcommand sections affected by step 3; do not touch the `init` section.

**Deliverables**: `skills/working-async/scripts/wkas/docs/cli.md` (eight per-command edits; Behavior + Exit codes additions). No other file edits.
**Consistency Checks**: `grep -c "must run on main" skills/working-async/scripts/wkas/docs/cli.md` (expected: PASS)
**Commit**: `docs(wkas): document HEAD-on-main precondition for PI commands`

## Step 5: Full regression sweep

**Goal**: Confirm the wider test suite is green and no PI handler suite picked up an unintended dependency on running off `main`.

**Implementation Logic**:
Run the full `cargo test --release` suite. Investigate any pre-existing test that fails because its fixture invoked a PI command from a non-main branch — those fixtures must move to `main` before the call (or the call must move out of the fixture); document any such adjustment briefly inside the test file.

**Deliverables**: Any test-fixture adjustments required to keep the suite green — typically one or two lines per affected test file. If no adjustments are needed, this step still commits a no-op `cargo test --release` proof in CI logs (skip the commit in that case — see Note below).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `chore(wkas): post-PI-alignment regression sweep`
