# routine-prompt Reference

**Goal**: Author `references/routine-prompt.md` — the coordinator-loop template, the cadence self-gating loop, the verb-validation reminder, and the runtime-agnostic scheduling methodology.
**Pre-conditions**:
- [ ] `test-definition.md` (B-0) is done — the verb-drift and self-gating scenarios scope this reference
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `skills/working-async-setup/references/routine-prompt.md` exists; TOC if > 100 lines [static]
- ⬜ It carries the coordinator-loop template (KT artifact D) with `<PROJECT>`/`<PATH>` as the only edits, and a per-verb `wkas <verb> --help` validation reminder (verb-drift hazard) [static]
- ⬜ It encodes cadence self-gating (loop skips topics whose last cycle is newer than their declared cadence) and a runtime-agnostic scheduling methodology with NO hardcoded MCP tool names [static]
**References**: [KT usd-bio v1 §Artifacts D, E and §Open Questions (c)](/Users/hacker/Documents/explore/async_work_style/__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — routine template, schedule params, the self-gating resolution · [Approved plan §A7, A8 and §Decisions locked (cadence, scheduling)](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — verb re-validation, self-gating, runtime-agnostic scheduling · [wkas-patterns](/Users/hacker/Documents/explore/async_work_style/skills/working-async/references/wkas-patterns.md) — the real cycle verbs the template must use

## Step 1: Author the coordinator-loop template with verb-validation

**Goal**: Transcribe the routine-prompt template and the per-verb `--help` validation reminder.

**Implementation Logic**:
Create `references/routine-prompt.md`. Transcribe KT artifact D: a self-contained coordinator-loop prompt where `<PROJECT>` and `<PATH>` are the only edits — invoke `/working-async`, loop one full cycle per wake-eligible topic not yet worked this session (read manifest → begin-cycle → work → dispatch verifier → finish-cycle with outcome), report per topic. State the binding A7 reminder: every `wkas` verb the prompt encodes must be re-validated via `wkas <verb> --help` exit code against the installed CLI before scheduling — the prompt must contain only verbs that pass. This is the prompt↔CLI verb-drift hazard killer (the cloned `wkas next --explain` / `wkas wake <slug>` failure). Prefer machine-readable `--format json`/`--format llm` for autonomous runs.

**Deliverables**: `skills/working-async-setup/references/routine-prompt.md` (coordinator-loop template with `<PROJECT>`/`<PATH>` placeholders; per-verb `wkas <verb> --help` validation reminder; `--format json|llm` preference)
**Consistency Checks**: `grep -qE 'wkas <verb> --help|--help' skills/working-async-setup/references/routine-prompt.md && grep -qiE 'working-async' skills/working-async-setup/references/routine-prompt.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): author routine-prompt template with verb-surface validation`

## Step 2: Author self-gating and runtime-agnostic scheduling

**Goal**: Encode the cadence self-gating loop and the no-MCP-names scheduling methodology.

**Implementation Logic**:
Add to `references/routine-prompt.md`: the cadence self-gating mechanism (KT open-question resolution (c)) — a single schedule; the coordinator loop skips any topic whose last cycle is newer than its declared cadence, so per-topic cadence rides on one per-project cron with zero CLI change. The scheduling methodology is runtime-agnostic: describe cron-expression semantics in local TZ, the self-contained prompt, run-once pre-approval, and the app/runtime-liveness caveat (overnight slots defer if the runtime is not live) — and instruct the agent to use whatever scheduling facility the runtime provides, with NO hardcoded MCP scheduling tool names.

**Deliverables**: `skills/working-async-setup/references/routine-prompt.md` (self-gating loop description; runtime-agnostic scheduling methodology; liveness caveat; explicit "no MCP tool names" rule)
**Consistency Checks**: `grep -qiE 'self-gat|cadence' skills/working-async-setup/references/routine-prompt.md && ! grep -qiE 'mcp__|scheduled-tasks|CronCreate' skills/working-async-setup/references/routine-prompt.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): add cadence self-gating and runtime-agnostic scheduling to routine-prompt`
