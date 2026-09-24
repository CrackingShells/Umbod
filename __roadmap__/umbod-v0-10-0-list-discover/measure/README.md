# Measure And Verify

## Context
Depth 2 of the v0.10.0 campaign: runs only after both depth-1 leaves (`list_command`, `discover_parallel_walk`) are merged. Attacks the integrated result once, and measures the parallel walk on real trees. Produces a verifier report and the round-06 findings report.

## Goal
Turn "both leaves pass their own gates" into "the integrated tree is correct and the parallel default is justified by measurement".

## Pre-conditions
- [ ] Both depth-1 leaves merged `--no-ff` into `claude/umbod-ux-updates-c8ae87` and the coordinator's seam review is done

## Success Gates
- ⬜ `verify_integrated` findings all resolved or recorded as accepted risk
- ⬜ Round-06 findings report committed with timing table and real-tree parity diff

## Status
```mermaid
graph TD
    verify_integrated[Verify Integrated]:::planned
    discover_parallelism_findings[Discover Parallelism Findings]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `verify_integrated.md` | 📄 Leaf Task | ⬜ Planned |
| `discover_parallelism_findings.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
