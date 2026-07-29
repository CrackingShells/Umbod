# Release

## Context
Terminal node. Runs only after the falsifiability proof is recorded. Produces the v0.7.2 tag and the two out-of-scope reports this campaign deliberately did not act on.

## Goal
v0.7.2 released per `docs/release.md`, with the version bump landing on `main` on top of the merges rather than inside any feature branch.

## Pre-conditions
- [ ] Falsifiability proof recorded; `cargo test` green; working tree clean

## Success Gates
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` → `v0.7.2`
- ⬜ Annotated `v0.7.2` tag on `main`; bump commit is the tag's target and sits ON TOP of the leaf merges
- ⬜ `umbod doctor` reports fresh after reinstall from the canonical checkout
- ⬜ Both deferred items filed as reports

## Status
```mermaid
graph TD
    release_v0_7_2[Cut v0.7.2]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `release_v0_7_2.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
