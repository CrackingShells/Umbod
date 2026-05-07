# Phase 4: walkthrough verification

## Context

Phase 4 of amendment A1: the end-to-end verification walkthrough, originally at `cli/commands/integration/verification/walkthrough.md`, now relocated here so it runs after the amendment's impl, doc, and test corrections. Walkthrough produces the `__reports__/working_async_skill_e2e/` artifacts (00-walkthrough_v0.md + 01-knowledge_transfer_v0.md) per the existing leaf's success gates. Sandbox is `tests/test_2/` (fresh, post-A1).

## Reference Documents

- [R01 design plan](../../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — §"Verification" lists the 12-step walkthrough this leaf executes
- [R02 gap analysis](../../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — drift caught in the original tests/test_1/ run
- [R03 architecture](../../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design the walkthrough now exercises

## Goal

Drive the 12-step verification walkthrough on a real low-stakes topic in `tests/test_2/`, exercising the corrected post-A1 PI workflow end-to-end.

## Pre-conditions

- [ ] All P1 + P2 + P3 amendment leaves done (impl + docs + tests reflect post-A1 design)
- [ ] Fresh sandbox at `tests/test_2/`; `tests/test_1/` left as historical record of pre-A1 drift
- [ ] `wkas` on PATH

## Success Gates

- ✅ Walkthrough leaf done; both reports authored under `__reports__/working_async_skill_e2e/`
- ✅ All 12 verification steps pass on `tests/test_2/`

## Status
```mermaid
graph TD
    walkthrough[End-to-end walkthrough on a low-stakes topic]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `walkthrough.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
