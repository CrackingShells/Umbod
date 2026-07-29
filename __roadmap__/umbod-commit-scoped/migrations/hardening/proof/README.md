# Proof and release

## Context
The last gate before shipping. Every assertion this campaign added is deliberately broken to confirm it goes red, because a regression test that cannot fail is worse than none — and this suite has just demonstrated that at scale (2 cleanliness assertions in 923 tests). Only after the recorded red/green transitions does the release run.

## Goal
Prove the new coverage is falsifiable, then cut v0.7.2 with the repo's rebase-then-merge-with-no-ff discipline.

## Pre-conditions
- [ ] Cleanliness sweep merged; `cargo test` green; all five e2e scenarios green

## Success Gates
- ⬜ Every row of the falsifiability matrix has a recorded RED, quoting the diagnostic
- ⬜ All reverts restored and `cargo test` green afterwards
- ⬜ `v0.7.2` tagged on `main`, annotated, with the bump commit on top of the merges
- ⬜ `umbod doctor` reports fresh (not STALE) after reinstall from the canonical checkout

## Status
```mermaid
graph TD
    falsifiability_proof[Falsifiability proof]:::planned
    release[Release]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `falsifiability_proof.md` | 📄 Leaf Task | ⬜ Planned |
| `release/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
