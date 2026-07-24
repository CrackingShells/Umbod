# Release

## Context
The terminal node: cut v0.7.0 after all feature/test/doc leaves are merged to main. Retires the cliff major-bump footgun and regenerates the changelog. Runs last, on main, per the bump-on-top house rule.

## Goal
Land v0.7.0 with a synced Cargo.lock and a regenerated CHANGELOG documenting the breaking `--worklog` removal.

## Pre-conditions
- [ ] All feature, test, and doc leaves merged to main via `--no-ff`

## Success Gates
- ✅ `git cliff --bumped-version --include-path "skills/umbod/**"` → `v0.7.0`; Cargo.toml/Cargo.lock/CHANGELOG updated on main

## Status
```mermaid
graph TD
    version_bump[cliff flip + 0.7.0 + CHANGELOG]:::planned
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
