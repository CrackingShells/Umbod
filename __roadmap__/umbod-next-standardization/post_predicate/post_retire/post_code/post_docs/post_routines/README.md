# Release

## Context
Final release level. Depends on `setup_routines` and all prior leaves. Contains the semver bump + CHANGELOG finalize, landed on `main`.

## Goal
Bump semver and finalize the changelog on `main` after all `--no-ff` leaf merges.

## Pre-conditions
- [ ] `setup_routines` merged; all prior leaves done

## Success Gates
- ✅ semver bumped on `main` atop the merges; CHANGELOG finalized; `umbod --version` reflects the bump [run]

## Status
```mermaid
graph TD
    release_bump[Release bump]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `release_bump.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
