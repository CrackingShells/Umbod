# Hardening

## Context
Runs after all four migrations land. Extends the cleanliness invariant to the commands this campaign did NOT migrate (`priority`, `pause`/`resume`/`reopen`/`close`, and the finish-cycle merge-back), so their already-correct behaviour is pinned rather than merely presumed, and then proves the whole set of new assertions is falsifiable before anything is released.

## Goal
Every command that creates a commit has a test asserting the repository is clean afterwards, and every one of those assertions is demonstrated to fail against the unfixed code.

## Pre-conditions
- [ ] All four migrations merged; `cargo test` green
- [ ] `tests/e2e/04` and `05` green

## Success Gates
- ⬜ A cleanliness assertion exists for `priority`, `pause`, the four finish-cycle outcome branches, the end-to-end `commit_format` flow, and the post-finish-cycle gated-command path
- ⬜ No new `#[test]` function added by the sweep — assertions are added to existing tests
- ⬜ Each revert in the falsifiability matrix produces a recorded RED with a useful diagnostic
- ⬜ `cargo test` ≥923 passed / 0 failed at the end

## Status
```mermaid
graph TD
    cleanliness_sweep[Cleanliness assertions across existing tests]:::planned
    proof[Proof and release]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `cleanliness_sweep.md` | 📄 Leaf Task | ⬜ Planned |
| `proof/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
