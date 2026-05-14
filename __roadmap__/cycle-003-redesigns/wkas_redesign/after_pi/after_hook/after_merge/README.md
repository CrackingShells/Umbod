# Verification gate

## Context
Depth-4 verification gate. Runs only after every implementation leaf in the chain is done. The single leaf fires cycle-4 against `tests/test_3/crp` and audits the resulting stream against the campaign's top-level success gates.

## Goal
Validate the V1 redesign on a real cycle before declaring the campaign done.

## Pre-conditions
- [ ] `cycle_merge_pair` is `done`
- [ ] `cargo test --release` is green across `wkas`

## Success Gates
- ✅ `fire_cycle_4.md` complete with both step gates green

## Status
```mermaid
graph TD
    fire_cycle_4[Fire cycle-4 walkthrough on test_3/crp]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `fire_cycle_4.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
