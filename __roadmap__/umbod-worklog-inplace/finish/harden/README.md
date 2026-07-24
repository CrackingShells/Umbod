# Safety gates + reclaim split

## Context
Correctness hardening after the in-place seal lands: the unauthored-refusal gate, the L3 clean-tree exemption, and the reclaim split (`safety_gates`), then the parallel finalize tier (tests, docs, release). Depends on `inplace_seal`.

## Goal
The refactor is safe and complete: no unauthored worklogs, no false L3 refusals, no reclaim data loss, then verified + documented + released.

## Pre-conditions
- [ ] `inplace_seal` merged into the integration branch

## Success Gates
- ✅ `safety_gates` merged; finalize tier (regression suite, docs, release) complete with full `cargo test` green and v0.7.0 cut

## Status
```mermaid
graph TD
    safety_gates[Unauthored gate + L3 exemption + reclaim split]:::inprogress
    finalize[Tests, docs, release]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `safety_gates.md` | 📄 Leaf Task | 🔄 In Progress |
| `finalize/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
