# Post-docs routines

## Context
Routines + release level. Depends on the rewritten CLI reference. Contains the setup-routine realignment, then the release bump deeper.

## Goal
Realign the umbod-setup routines/evals to the new verb surface, then cut the release.

## Pre-conditions
- [ ] `skill_flow_docs` + `cli_reference_docs` merged

## Success Gates
- ✅ setup routines/evals select via `umbod next`; every routine verb passes `--help`; release bumped on `main` [run]

## Status
```mermaid
graph TD
    setup_routines[Setup routines]:::inprogress
    post_routines[Release]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `setup_routines.md` | 📄 Leaf Task | 🔄 In Progress |
| `post_routines/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
