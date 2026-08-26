# Enforcement And Docs

## Context
The three consumers of the new `paths` helper (project registry, discover, global flag resolution), each touching a disjoint file, followed by the docs regen that closes the loop across all of them plus the misc_fixes refusal change.

## Goal
Wire every path-shaped CLI input through the shared helper with a consistent two-tier error mapping, then regenerate the docs.

## Pre-conditions
- [ ] `add_shared_path_validation_helper.md` merged to the integration branch

## Success Gates
- ✅ All three enforcement leaves and `docs_and_release_prep/` done and merged

## Status
```mermaid
graph TD
    enforce_project_add_reassign_validation[Enforce Project Add/Reassign Validation]:::planned
    retype_discover_root_check[Retype Discover Root Check]:::planned
    fail_fast_root_resolution[Fail-Fast Root Resolution]:::planned
    docs_and_release_prep[Docs And Release Prep]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `enforce_project_add_reassign_validation.md` | 📄 Leaf Task | ⬜ Planned |
| `retype_discover_root_check.md` | 📄 Leaf Task | ⬜ Planned |
| `fail_fast_root_resolution.md` | 📄 Leaf Task | ⬜ Planned |
| `docs_and_release_prep/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
