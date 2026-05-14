# Cycle merge architecture gate

## Context
Depth-3 gate that runs only after `hook_redesign` is done. The single leaf here owns the symmetric merge pair: extracts the `merge_no_ff` helper from `wkas close`, wires it into `begin-cycle` for the `main → topic` sync, and into `finish-cycle` for the `topic → main` merge-back including the refuse-on-conflict path and the re-run safety detection.

## Goal
Land the cycle-boundary synchronization once the hook is no longer fighting it.

## Pre-conditions
- [ ] `hook_redesign` is `done` — the hook accepts mid-cycle commits and tagged-cycle staging rejections are in place
- [ ] `cargo test --release` is green

## Success Gates
- ✅ `cycle_merge_pair.md` complete with all five step gates green
- ✅ `cargo test --release` passes after the leaf
- ✅ Closed cycle in a fresh integration test ends up as a `--no-ff` merge commit on `main`

## Status
```mermaid
graph TD
    cycle_merge_pair[Cycle merge pair (begin-cycle sync + finish-cycle merge-back)]:::inprogress
    after_merge[Verification gate]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `cycle_merge_pair.md` | 📄 Leaf Task | 🔄 In Progress |
| `after_merge/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
