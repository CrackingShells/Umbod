# Reconcile plan file with corrected interpretation

**Goal**: Update `~/.claude/plans/yeah-but-i-told-sequential-whale.md` to remove stale `.wkas/worktrees/<slug>/`-as-`wkas`-side-effect language; clarify that "main is undisturbed" is a git-history concern, not a filesystem-tree concern.
**Pre-conditions**:
- [ ] Branch `task/a1-plan-reconciliation` from `milestone/working-async-skill`
- [ ] Gap analysis + architecture reports exist
**Success Gates**:
- ⬜ Plan lines 140–141 (worktree-per-active-topic blurb in §"Adopted V1 changes") updated to make clear the runtime owns worktrees, `wkas` does not
- ⬜ Plan lines 517–518 (Topic lifecycle Create) updated: `wkas init` commits the four PI files into `<project>/__threads__/<topic>/` on main and creates `topic/<slug>` from main HEAD; no worktree side effect
- ⬜ Plan lines 535–540 (§"Git discipline > Worktrees" subsection) updated to describe runtime-managed worktrees
- ⬜ Plan line 577 (CLI surface table row for `wkas init`) updated: drops the "creates a worktree" clause
- ⬜ The plan's §"Validation operations (V0)" subsection (around line 755+) is consistent with the post-A1 sandbox setup
- ⬜ `! grep -qE '\.wkas/worktrees/<slug>/|wkas init creates a worktree' ~/.claude/plans/yeah-but-i-told-sequential-whale.md` (PASS)
**References**: [R01 gap analysis](../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root-cause analysis of the plan-text-vs-plan-spirit tension, [R02 architecture](../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design

---

## Step 1: Apply targeted edits to the four affected plan-file regions

**Goal**: Reword in place; preserve the plan's overall structure and history.

**Implementation Logic**:
1. Edit `~/.claude/plans/yeah-but-i-told-sequential-whale.md`:
   - Lines 140–141 (in §"Adopted V1 changes"): reword to: "Switch branch model from `git checkout` per topic to `git worktree` per active topic, **owned by the runtime that fires the LLM cycle agent (Cowork / `claude --print` / scheduled task), not by `wkas init`**. The runtime invokes the cycle agent inside a worktree of `topic/<slug>`; `wkas` does not create or remove worktrees. `wkas wake` returns manifest paths for the agent to read; the runtime owns the cwd. Merge with `--no-ff` on closure (preserves narrative)."
   - Lines 517–518 (in §"Topic lifecycle > Create"): change to: "(CLI scaffolds STATUS.md + INTENT.md + INBOX.md + QUESTIONS.md with valid frontmatter into `<project>/__threads__/<topic-slug>/` on main, commits initial state on main, creates `topic/<slug>` branch from that commit, installs the pre-commit hook on first project use). PI then opens INTENT.md at the conventional project-root path, writes the brief, optionally seeds INBOX.md, runs `wkas validate`. The next scheduled wake-up is invoked by the runtime inside a worktree of `topic/<slug>`."
   - Lines 535–540 (§"Git discipline > Worktrees"): rewrite to: "**Worktrees are runtime-owned, not `wkas`-owned.** The runtime that fires the LLM cycle agent creates a worktree of `topic/<slug>` at a path of its choosing, invokes the agent inside it, and may remove the worktree afterward. `wkas init` and `wkas close` do not touch worktrees. The PI's main checkout is undisturbed; the LLM cycle agent's worktree is its sandbox for cycle commits on `topic/<slug>`. Merge with `--no-ff` at close."
   - Line 577 (CLI table row for `wkas init`): drop the "`creates a worktree at `<project>/.wkas/worktrees/<slug>/`,`" clause.
   - §"Validation operations (V0)" subsection (around line 755+): re-verify the per-cycle invocation skeleton matches the post-A1 sandbox setup (skill in `<sandbox>/.claude/skills/working-async/`, fresh `git init`, `wkas init` commits on the sandbox's main).
2. The plan's §"Verification" walkthrough text (around line 676+) describes test-procedure outcomes that survive the worktree decoupling — no change.
3. After editing, search the plan for any remaining `.wkas/worktrees` mentions; remove or annotate.

**Deliverables**: `~/.claude/plans/yeah-but-i-told-sequential-whale.md` (edited at the four regions plus the V0 subsection cleanup).
**Consistency Checks**: `! grep -qE '\.wkas/worktrees/<slug>/|wkas init creates a worktree' ~/.claude/plans/yeah-but-i-told-sequential-whale.md` (expected: PASS)
**Commit**: `docs(plan): reconcile worktree language with runtime-owned model`
