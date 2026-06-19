# Post-Authoring

## Context
Runs after `authoring/` is fully done (all five artifacts + the consistency gate). Holds the finalization chain: evals (B-2) → install/verify (B-3) → description-opt (B-4). These are strictly sequential — each depends on the previous step's output — so they nest by depth rather than sit as siblings.

## Reference Documents
- [R01 Approved plan §Development methodology steps 4–7 and §Verification (Track B)](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the Claude A/B loop, symlink, end-to-end dry-run, description-last sequence
- [R11 B-0 test-definition leaf](../test-definition.md) — the scenarios the evals and dry-run exercise

## Goal
Evaluate the authored skill, install and verify it end-to-end, then optimize its description last.

## Pre-conditions
- [ ] `authoring/` is done — SKILL.md + 3 references + INTENT template exist and pass the consistency gate

## Success Gates
- ✅ All children (`evals.md`, `post-evals/`) are done [static]

## Status
```mermaid
graph TD
    evals[B-2 Skill-Creator Evals + A/B Loop]:::inprogress
    post-evals[Post-Evals]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `evals.md` | 📄 Leaf Task | 🔄 In Progress |
| `post-evals/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
