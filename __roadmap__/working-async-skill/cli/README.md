# wkas CLI implementation

## Context

Implements the Rust `wkas` CLI that enforces the asymmetric-async protocol. Runs after `cargo_scaffold.md` produces the project skeleton. Decomposes into five parallel core modules at this level, then a `commands/` subdir at depth +1 that builds the user-facing command surface on top of those modules.

## Reference Documents

- [R01 design plan §wkas CLI / §FSM / §Auto-flip rules](../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Authoritative spec for the CLI commands, FSM states, content-hash predicates, and worktree model.

## Goal

Deliver a buildable Rust workspace under `skills/working-async/scripts/wkas/` exposing all 16 commands from the design, with module boundaries that map to FSM concerns: state, topics, git ops, cycles, validate.

## Pre-conditions

- [ ] `cargo_scaffold.md` complete: `Cargo.toml`, `src/main.rs` parser stub, `wkas --help` runs
- [ ] Design plan FSM and CLI sections re-read

## Success Gates

- ✅ All five core modules under `src/` build without warnings: `state`, `topics`, `git_ops`, `cycles`, `validate`
- ✅ `commands/` subdir delivers all 16 commands wiring core modules to the CLI parser
- ✅ Pre-commit hook + cross-skill integration (under `commands/integration/`) installs and runs at `wkas init` time
- ✅ End-to-end walkthrough (under `commands/integration/verification/`) passes

## Status
```mermaid
graph TD
    module_state[module_state]:::planned
    module_topics[module_topics]:::planned
    module_git_ops[module_git_ops]:::planned
    module_cycles[module_cycles]:::planned
    module_validate[module_validate]:::planned
    commands[wkas command implementations]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `module_state.md` | 📄 Leaf Task | ⬜ Planned |
| `module_topics.md` | 📄 Leaf Task | ⬜ Planned |
| `module_git_ops.md` | 📄 Leaf Task | ⬜ Planned |
| `module_cycles.md` | 📄 Leaf Task | ⬜ Planned |
| `module_validate.md` | 📄 Leaf Task | ⬜ Planned |
| `commands/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
