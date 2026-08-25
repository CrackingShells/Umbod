# Command Handlers

## Context
Third phase, after `cli_surface` establishes the compiling clap skeleton. Three parallel leaves fill in behavior: `root_resolution` (global `--directory`/`--project` rooting through dispatch/shims/doctor), `project_command` (registry CRUD), `discover_command` (filesystem scan). They are independent — registry commands need no project root, so they do not depend on `root_resolution`. `main.rs` is the one shared seam (coordinator-resolved on rebase). Then `integration/` covers all three jointly.

## Goal
Implement the three project-API handlers on the compiling cli_surface skeleton, each reusing the depth-0 foundations and existing idioms.

## Pre-conditions
- [ ] `cli_surface` merged: crate compiles with `Project`/`Discover` variants + global args (stub handlers)

## Success Gates
- ✅ `umbod --directory <p>`/`--project <n>` root correctly; default `.` == `current_dir()`; back-compat suite green
- ✅ `umbod project` CRUD and `umbod discover` scan work with `--confirm` preview/apply
- ✅ `cargo test` green across all three handlers

## Status
```mermaid
graph TD
    root_resolution[Root Resolution (global args + threading)]:::inprogress
    project_command[umbod project (registry CRUD)]:::inprogress
    discover_command[umbod discover (filesystem scan)]:::inprogress
    integration[Integration (e2e + docs)]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `root_resolution.md` | 📄 Leaf Task | 🔄 In Progress |
| `project_command.md` | 📄 Leaf Task | 🔄 In Progress |
| `discover_command.md` | 📄 Leaf Task | 🔄 In Progress |
| `integration/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
