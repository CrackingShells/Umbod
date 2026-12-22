# Surfaces: inbox CLI, ack and show

## Context
Runs after `inbox_model` has merged. Two parallel leaves consume `src/inbox.rs`: `inbox_cli_surface` (the `umbod inbox` grammar) and `ack_show_keys` (keys in `show` and `inbox-ack`). They share `src/cli.rs`, but in different `Command` variants; the coordinator rebases the second one onto the first.

## Goal
Both consumer surfaces speak the new model and the `answer` grammar.

## Pre-conditions
- [ ] `inbox_model` merged into `claude/goofy-mendel-2711c0`: `test -f skills/umbod/scripts/umbod/src/inbox.rs`.

## Success Gates
- ⬜ Both leaves merged with `--no-ff`; full `cargo test` passes on the integration branch after the second rebase.

## Status
```mermaid
graph TD
    inbox_cli_surface[umbod inbox parity with answer]:::inprogress
    ack_show_keys[Keys in show and inbox-ack]:::inprogress
    close_out[Close-out: docs and e2e]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `inbox_cli_surface.md` | 📄 Leaf Task | 🔄 In Progress |
| `ack_show_keys.md` | 📄 Leaf Task | 🔄 In Progress |
| `close_out/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
