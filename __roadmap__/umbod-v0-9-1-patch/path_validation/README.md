# Project Path Validation

## Context
Umbrella for the project-path-validation fix: a shared absolutize/existence-check helper, its three independent consumers (project registry, discover, global flag resolution), and the docs regen that closes the loop. Runs fully in parallel with `misc_fixes/`.

## Goal
Make every path-shaped input (`project --add`/`--reassign`, `--directory`/`--project`) fail fast with two distinguishable typed errors, then keep the docs truthful.

## Pre-conditions
- [ ] `cd skills/umbod/scripts/umbod && cargo test --test cmd_project --test cmd_discover --test cmd_root_resolution` passes on the current tip (baseline before any fixture rewrites)

## Success Gates
- ✅ `add_shared_path_validation_helper.md` and every leaf under `enforcement_and_docs/` done and merged to the integration branch

## Status
```mermaid
graph TD
    add_shared_path_validation_helper[Add Shared Path Validation Helper]:::done
    enforcement_and_docs[Enforcement And Docs]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `add_shared_path_validation_helper.md` | 📄 Leaf Task | ✅ Done |
| `enforcement_and_docs/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `add_shared_path_validation_helper.md` | task/add-shared-path-validation-helper | 1 | Merged `c2b03c5`. Verified — accepted as-is (anyhow::Result + downcast_ref deviation reviewed and sound). |
