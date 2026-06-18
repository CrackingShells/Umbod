# Post-Test-Definition

## Context
Runs after the test-definition report (B-0). Holds the two phases that consume it: `authoring/` (write SKILL.md + 3 references + INTENT template + a consistency gate) and `post-authoring/` (evals, install/verify, description-opt). Authoring runs first because the evals and install steps need the authored artifacts; the test matrix from B-0 is the input to both.

## Reference Documents
- [R01 Approved plan §Track B structure and §Development methodology](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — skill folder layout, best-practices constraints, author→eval→install→describe sequence
- [R11 B-0 test-definition leaf](../test-definition.md) — the leaf whose report seeds authoring's coverage and the evals baseline

## Goal
Author the skill artifacts, then evaluate, install, and finalize them against the B-0 test matrix.

## Pre-conditions
- [ ] `test-definition.md` (B-0) is done — the risk-driven test matrix exists under `__reports__/working-async-setup/`

## Success Gates
- ✅ All children (`authoring/`, `post-authoring/`) are done [static]

## Status
```mermaid
graph TD
    authoring[B-1 Skill Authoring]:::planned
    post-authoring[Post-Authoring]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `authoring/` | 📁 Directory | ⬜ Planned |
| `post-authoring/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
