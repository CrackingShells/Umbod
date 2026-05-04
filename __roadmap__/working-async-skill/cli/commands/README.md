# wkas command implementations

## Context

Wires the five core modules (`state`, `topics`, `git_ops`, `cycles`, `validate`) into the user-facing CLI command surface. Six parallel command-group leaves at this level (PI lifecycle / PI read / PI signaling / LLM cycle / LLM signaling / UX polish), then an `integration/` subdir at depth +1 covering the pre-commit hook installer and cross-skill integration, then a `verification/` subdir at depth +2 for the end-to-end walkthrough.

## Reference Documents

- [R01 design plan §wkas CLI](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Full command surface with role-tagged tables.

## Goal

Implement all 16 `wkas` commands (init, status, show, asks, next, validate, pause, resume, reopen, close, priority, inbox, ack, wake, diff, begin-cycle, finish-cycle, abort-cycle, ask, inbox-ack) wiring core modules to the CLI parser, with role-tagged help text, terminal-aware colored output, and `--json` / `--no-color` escape hatches.

## Pre-conditions

- [ ] All five core module leaves done (`module_state`, `module_topics`, `module_git_ops`, `module_cycles`, `module_validate`)
- [ ] CLI parser stub from `cargo_scaffold` understands subcommand routing

## Success Gates

- ✅ `wkas <subcommand> --help` produces clear, role-tagged help text for every command
- ✅ Every command exits with appropriate exit code (0 = success, non-zero with structured stderr on failure)
- ✅ `--no-color` and `--json` flags work consistently across all commands
- ✅ Pre-commit hook installer works (under `integration/`)
- ✅ End-to-end walkthrough passes (under `integration/verification/`)

## Status
```mermaid
graph TD
    cmd_pi_lifecycle[cmd_pi_lifecycle]:::planned
    cmd_pi_read[cmd_pi_read]:::planned
    cmd_pi_signaling[cmd_pi_signaling]:::planned
    cmd_llm_cycle[cmd_llm_cycle]:::planned
    cmd_llm_signaling[cmd_llm_signaling]:::planned
    cmd_ux_polish[cmd_ux_polish]:::planned
    integration[Pre-commit hook and cross-skill integration]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `cmd_pi_lifecycle.md` | 📄 Leaf Task | ⬜ Planned |
| `cmd_pi_read.md` | 📄 Leaf Task | ⬜ Planned |
| `cmd_pi_signaling.md` | 📄 Leaf Task | ⬜ Planned |
| `cmd_llm_cycle.md` | 📄 Leaf Task | ⬜ Planned |
| `cmd_llm_signaling.md` | 📄 Leaf Task | ⬜ Planned |
| `cmd_ux_polish.md` | 📄 Leaf Task | ⬜ Planned |
| `integration/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
