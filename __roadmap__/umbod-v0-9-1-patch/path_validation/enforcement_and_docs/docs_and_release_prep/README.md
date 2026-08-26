# Docs And Release Prep

## Context
Final leaf of the campaign: regenerate `docs/cli.md` and `examples/regen_docs.rs` to reflect every code change above, across both `misc_fixes/` and `path_validation/`.

## Goal
Make `docs/cli.md` and its generator truthful to the fixed behavior, with no stale defect notes remaining.

## Pre-conditions
- [ ] `enforce_project_add_reassign_validation.md`, `retype_discover_root_check.md`, and `fail_fast_root_resolution.md` all merged, and `misc_fixes/fix_refusal_exit_codes.md` merged too

## Success Gates
- ✅ `regen_docs_and_close_gaps.md` done and merged

## Status
```mermaid
graph TD
    regen_docs_and_close_gaps[Regen Docs And Close Gaps]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `regen_docs_and_close_gaps.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
