# Update tests to assert PI files on main

**Goal**: Audit and update the test suite so every test reflects post-A1 reality: PI files on main, no `.wkas/worktrees/`, `wkas ack` commits with `pi-ack(<slug>):`, `wkas wake` does not switch cwd.
**Pre-conditions**:
- [ ] Branch `task/a1-update-tests` from `milestone/working-async-skill`
- [ ] All sibling P1 + P2 leaves done (impl reflects what tests will assert)
- [ ] Sibling P3 `revise_references` done (docs match impl, so `grep` checks for stale doc strings stay accurate)
**Success Gates**:
- ⬜ Full test suite passes: `cargo test --release`
- ⬜ `cargo clippy --release --all-targets -- -D warnings` clean
- ⬜ No test asserts the existence of `.wkas/worktrees/` after `wkas init`
- ⬜ No test asserts that `__threads__/<slug>/` is absent from main
- ⬜ `tests/precommit_e2e.rs` still passes (hook still works post-A1)
- ⬜ `tests/cmd_init.rs` covers the post-A1 main-anchored scaffolding (delivered by sibling leaf `init_commits_on_main` Step 2; this leaf verifies regression coverage and adds whatever's missing)
- ⬜ `tests/cmd_ack.rs` covers the new commit behavior (delivered by sibling leaf `ack_commits_pi_edits` Step 3; this leaf adds integration-level coverage if needed)
**References**: [R01 gap analysis](../../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md), [R02 architecture](../../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md)

---

## Step 1: Audit and patch remaining tests for worktree assumptions

**Goal**: Find and fix any test that still assumes the pre-A1 worktree-on-init behavior.

**Implementation Logic**:
1. Run a sweep across `tests/`:
   ```
   colgrep -e "\.wkas/worktrees|create_worktree|worktree_path|ensure_gitignore_entry" -c "tests assuming pre-A1 worktree side-effects of wkas init"
   ```
   For each hit:
   - If the test asserts presence of `.wkas/worktrees/<slug>/`: replace with assertion of presence of `__threads__/<slug>/` at project root.
   - If the test imports the dropped `git_ops` symbols: remove imports (sibling P1 leaf already drops them).
   - If the test exercises `git worktree add` flow via `wkas`: drop or rewrite to test the runtime-owned model (out of `wkas` scope; the test should focus on what `wkas` actually owns).
2. `tests/precommit_e2e.rs`: update the test setup if it relied on the worktree path; the hook is installed at `.git/hooks/pre-commit` regardless of the post-A1 layout.
3. `tests/cmd_state_transitions.rs`: re-verify nothing assumes worktree presence.
4. `tests/cycle_*.rs`: verify the cycle-related tests still work — they operate against `__threads__/<slug>/cycles/...` paths which now live in topic-branch checkouts (still fine for tests that simulate via tempdirs).

**Deliverables**: Updated test files: any of `tests/cmd_state_transitions.rs`, `tests/cmd_dashboard.rs`, `tests/cmd_validate.rs`, `tests/precommit_e2e.rs`, `tests/precommit_conflict.rs`, `tests/roadmap_integration.rs` that had stale assertions.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep -q 'test result: ok'` (expected: PASS)
**Commit**: `test(working-async): patch remaining tests for runtime-owned worktree model`

---

## Step 2: Add a guard test that no `.wkas/worktrees/` is ever created by wkas

**Goal**: Lock in the architectural invariant with a single, blunt regression test.

**Implementation Logic**:
1. In `tests/cmd_init.rs` (extending the work from `init_commits_on_main` Step 2): add `cmd_init_never_creates_wkas_worktrees_dir` — runs `run_init`, then asserts `<project_root>/.wkas/worktrees/` does not exist. This test fails loudly if a future regression re-introduces worktree creation.
2. Optionally also add to `tests/cmd_close.rs` (if it exists): `cmd_close_never_touches_wkas_worktrees` — runs init then close, asserts `<project_root>/.wkas/worktrees/` does not exist before or after.

**Deliverables**: `tests/cmd_init.rs::cmd_init_never_creates_wkas_worktrees_dir` (and the close-side guard if a `cmd_close.rs` exists).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release cmd_init_never_creates 2>&1 | tail -3` (expected: PASS)
**Commit**: `test(working-async): guard test — wkas never creates .wkas/worktrees/`
