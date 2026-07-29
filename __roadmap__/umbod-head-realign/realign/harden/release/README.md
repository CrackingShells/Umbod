# Release

## Context
Terminal level. Runs only once every prior leaf has landed on `main` via `--no-ff`, because the version bump and changelog describe the merged feature set and land on top of those merges rather than inside any feature branch.

## Goal
Cut v0.7.1 per `docs/release.md`.

## Pre-conditions
- [ ] All prior leaves merged into `main` via `--no-ff` (feature complete on main)
- [ ] `cargo test` green on `main`

## Success Gates
- ⬜ `Cargo.toml` at `0.7.1`, `Cargo.lock` in sync, `CHANGELOG.md` carrying a `## [0.7.1]` entry
- ⬜ Annotated tag `v0.7.1` on the bump commit

## Status
```mermaid
graph TD
    version_bump[v0.7.1 bump and changelog]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `version_bump.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
