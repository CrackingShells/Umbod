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
    enforce_project_add_reassign_validation[Enforce Project Add/Reassign Validation]:::done
    retype_discover_root_check[Retype Discover Root Check]:::done
    fail_fast_root_resolution[Fail-Fast Root Resolution]:::done
    docs_and_release_prep[Docs And Release Prep]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `enforce_project_add_reassign_validation.md` | 📄 Leaf Task | ✅ Done |
| `retype_discover_root_check.md` | 📄 Leaf Task | ✅ Done |
| `fail_fast_root_resolution.md` | 📄 Leaf Task | ✅ Done |
| `docs_and_release_prep/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `enforce_project_add_reassign_validation.md` | task/enforce-project-add-reassign-validation | 3 | Merged `1396259`. Verified. Rebase conflict in main.rs with fail_fast_root_resolution's test resolved by coordinator (kept the __threads__/-containing fixture, satisfies both leaves); re-ran full suite + e2e after resolution. |
| `retype_discover_root_check.md` | task/retype-discover-root-check | 1 | Merged `d773c65`. Mechanical, no verifier needed. |
| `fail_fast_root_resolution.md` | task/fail-fast-root-resolution | 2 | Merged `6edf653`. Verified — manual binary probes confirmed all four exit-code scenarios distinctly. |
