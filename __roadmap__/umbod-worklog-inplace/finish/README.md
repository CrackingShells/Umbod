# finish-cycle in-place model

## Context
The finish-cycle half of the campaign: switch WORKLOG from a `--worklog` copy-in to sealing the in-place file (`inplace_seal`), then add the correctness gates and reclaim split (`harden`). Depends on `begin_template` (the template must exist on disk first). Sequential spine — both nodes touch `finish_cycle.rs`/`cycles.rs`.

## Goal
`finish-cycle` seals the agent's in-place WORKLOG, refuses if unauthored, exempts it from the clean-tree gate, and never lets reclaim delete it.

## Pre-conditions
- [ ] `begin_template` merged into the integration branch

## Success Gates
- ✅ `--worklog` gone; `write_cycle_files` seals in place; unauthored gate + L3 exemption + reclaim split all in place with `cargo test` green

## Status
```mermaid
graph TD
    inplace_seal[Remove --worklog; seal WORKLOG in place]:::inprogress
    harden[Safety gates + reclaim split]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `inplace_seal.md` | 📄 Leaf Task | 🔄 In Progress |
| `harden/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
