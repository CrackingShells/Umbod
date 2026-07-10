# Finalize: version bump

## Context
Depth-1 finalization group: caps the refactor after L1 (code) and L2 (docs) have
landed and integrated. Sits one level deeper than L1/L2 so BFS runs it only once the
parallel sibling level is verified — a version bump must reflect the finished change,
not precede it.

## Goal
Bump the umbod crate to v0.5.3 so the released version reflects the landed refactor.

## Pre-conditions
- [ ] L1 (`l1-flip-init-state`) and L2 (`l2-sync-onboarding-docs`) both `done` and integrated onto the campaign HEAD.

## Success Gates
- ✅ `Cargo.toml` version == `0.5.3`; `cargo build --release` succeeds; CHANGELOG has a `## [0.5.3]` entry if a CHANGELOG exists.

## Status
```mermaid
graph TD
    l3-semver-patch-bump[Semver patch bump to 0.5.3]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `l3-semver-patch-bump.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
