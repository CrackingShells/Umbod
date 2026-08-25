# project-api

## Context
umbod v0.9.0 campaign. Today every command is locked to the process cwd via a byte-identical
`cwd_project_root()` triple (`commands/{pi,llm,shared}/mod.rs`) plus doctor's `Repository::discover(".")`.
This campaign adds a **project API**: global `--directory <path>` / `--project <name>` args, a
`~/.config/umbod/projects.toml` registry with CRUD (`umbod project`), and a registry-populating scan
(`umbod discover`). It depends on nothing outside the umbod crate and produces a backward-compatible
CLI (no new flag ⇒ behavior identical to today). Integration branch: `claude/umbod-project-api-30c201`
off v0.8.2. Full design: `~/.claude/plans/this-is-a-session-imperative-umbrella.md`.

## Goal
Operate umbod on any registered project by name or arbitrary path without `cd`, adding a registry CRUD surface and a discovery scan while reusing existing idioms rather than reinventing them.

## Pre-conditions
- [ ] Baseline `cargo test` green at `skills/umbod/scripts/umbod/` (back-compat reference captured)
- [ ] Worktree crate confirmed real (not the `~/.claude` symlink); cargo 1.92 builds it
- [ ] `UMBOD_CONFIG_DIR` isolation strategy confirmed so tests never touch real `~/.config/umbod`

## Success Gates
- ✅ `umbod --directory <path> <cmd>` and `umbod --project <name> <cmd>` root correctly; `--project` overrides `--directory`; default `.` == `current_dir()` (whole pre-existing suite green unchanged)
- ✅ `umbod project [<name>] [--add/--remove/--rename/--reassign] [--confirm]` performs CRUD over `~/.config/umbod/projects.toml` with `--confirm` preview/apply parity
- ✅ `umbod discover <path> [--recursive] [--confirm]` registers dirs containing `__threads__/`, skipping name collisions with a warning
- ✅ No 4th atomic-write copy, no 2nd slug regex, no 16th `"__threads__"` literal, no 5th/6th render-dispatch copy (consolidations landed)
- ✅ `cargo run --example regen_docs -- --check` green; `tests/help_smoke.rs` green (no retired glyphs)

## Status
```mermaid
graph TD
    config_registry[Config + Registry Foundation]:::inprogress
    render_dispatch[Render-Dispatch Consolidation]:::inprogress
    surface[CLI Surface + Handlers]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `config_registry.md` | 📄 Leaf Task | 🔄 In Progress |
| `render_dispatch.md` | 📄 Leaf Task | 🔄 In Progress |
| `surface/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
