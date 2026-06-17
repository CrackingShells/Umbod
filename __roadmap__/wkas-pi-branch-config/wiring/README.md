# Branch wiring

## Context
Consumes `working_branch` and the generalized gate from `resolver` and threads them into the two remaining hardcoded-`main` surfaces. The two leaves split along disjoint file boundaries — `init` (`commands/pi/init.rs`) and the cycle-boundary merges (`commands/llm/{begin,finish}_cycle.rs`) — so they carry no merge risk against each other. `integration/` then verifies the wired behavior and updates the docs.

## Goal
Resolve the working branch at `init` gating and at both cycle-boundary merges instead of hardcoding `main`.

## Pre-conditions
- [ ] `resolver` done — `working_branch` and `assert_head_on_working_branch` available and build green

## Success Gates
- ✅ `wkas init` is refused off the configured working branch
- ✅ `begin-cycle` and `finish-cycle` merge against the resolved branch, not the literal `main`
- ✅ `cargo build` + existing suite green after both leaves land

## Status
```mermaid
graph TD
    init_gating[Init gating]:::planned
    cycle_merges[Cycle-boundary merges]:::planned
    integration[Integration]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `init_gating.md` | 📄 Leaf Task | ⬜ Planned |
| `cycle_merges.md` | 📄 Leaf Task | ⬜ Planned |
| `integration/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
