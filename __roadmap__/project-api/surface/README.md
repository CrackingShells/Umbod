# CLI Surface + Handlers

## Context
Second phase of the project-api campaign, after the depth-0 foundations (`config_registry`, `render_dispatch`). Owns the clap surface (`cli_surface`, the single writer of `cli.rs`) and the command handlers (`handlers/`) that consume the foundations. Produces the wired `umbod project`/`umbod discover` commands and the `--directory`/`--project` global rooting.

## Goal
Add the CLI surface and handlers for the project API on top of the config-registry and render-dispatch foundations, keeping `cli.rs` single-owned and each handler in its own module.

## Pre-conditions
- [ ] `config_registry` merged (ProjectRegistry, `fs_util::write_atomic`, promoted `validate_slug`)
- [ ] `render_dispatch` merged (`emit_view` helper available in `ux/render/`)

## Success Gates
- ✅ `cli_surface` compiles the whole crate with `Project`/`Discover` variants + global args present (stubs OK)
- ✅ `root_resolution`, `project_command`, `discover_command` land their handlers; `cargo test` green
- ✅ `umbod project --help` / `umbod discover --help` render the flag surface correctly

## Status
```mermaid
graph TD
    cli_surface[CLI Surface (cli.rs single owner)]:::inprogress
    handlers[Command Handlers]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `cli_surface.md` | 📄 Leaf Task | 🔄 In Progress |
| `handlers/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
