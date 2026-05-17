# Wake returns manifest only, no working-tree switch

**Goal**: Strip working-tree-switch semantics from `wkas wake`; the runtime owns the cycle agent's invocation directory, not `wkas`.
**Pre-conditions**:
- [ ] Branch `task/a1-wake-manifest-only` from `milestone/working-async-skill`
- [ ] Gap analysis report exists at `__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md`
**Success Gates**:
- ⬜ `wake` does NOT call any worktree-mgmt API (the worktree API will be removed in the sibling leaf; this leaf's success is measured by `wake`'s own behavior)
- ⬜ `wake`'s output schema includes the manifest paths (STATUS, INTENT, INBOX, QUESTIONS, prior HANDOFF, prior WORKLOG, latest report under `__reports__/`) but NO "switched to worktree" message and NO cd-ing
- ⬜ `tests/cmd_wake_diff.rs` updated: assertions about worktree switch are removed; assertions about manifest output are kept/added
- ⬜ Full test suite passes
**References**: [R01 gap analysis](../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root cause, [R02 architecture](../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — runtime-owns-worktree contract

---

## Step 1: Drop worktree-switch wording and behavior from wake

**Goal**: Make wake a pure read + manifest-emit command.

**Implementation Logic**:
1. In `src/commands/llm/wake.rs`: remove any code that resolves a worktree path, cd's, sets cwd, or invokes `git_ops::create_worktree`/related. The handler enumerates topics, applies auto-flips, ranks, and returns the chosen topic + manifest paths.
2. The output (text + JSON variants) drops the `worktree_path` field. The `branch` field stays (LLM agent uses it to confirm git-branch alignment from inside whatever worktree the runtime spawned it in).
3. In the doc comment: replace "switches to topic worktree" / "enters worktree" with "returns manifest paths; runtime is responsible for invoking the cycle agent inside a worktree of `topic/<slug>`".
4. In `tests/cmd_wake_diff.rs`: drop assertions that exercise worktree-switch paths; add assertions that the JSON output contains the manifest paths and the chosen branch name.

**Deliverables**: `src/commands/llm/wake.rs` (no worktree-mgmt calls; doc comment revised), `tests/cmd_wake_diff.rs` (assertions adjusted).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release cmd_wake_diff 2>&1 | grep -c 'test result: ok'` (expected: PASS)
**Commit**: `refactor(working-async): wake returns manifest only, no working-tree switch`
