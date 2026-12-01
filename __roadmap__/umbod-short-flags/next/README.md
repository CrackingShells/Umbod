# Next

## Context
Second level: runs after `short_flags_and_guard` and `docs_sync` are merged into the integration branch. Produces the adversarial verdict on the integrated result.

## Goal
Attack the integrated short flags and close every confirmed finding.

## Pre-conditions
- [ ] Both level-0 leaves merged `--no-ff`; coordinator integration review done

## Success Gates
- ⬜ `verify_integrated` done: findings fixed or accepted in campaign Gotchas

## Status
```mermaid
graph TD
    verify_integrated[Verify Integrated]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `verify_integrated.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
