# Close-out: docs and e2e

## Context
Runs after both surface leaves have merged. It realigns the reference docs, the CLI doc and the e2e scripts to the shipped surface.

## Goal
No doc or script still describes the old inbox surface or hand-editing.

## Pre-conditions
- [ ] `inbox_cli_surface` and `ack_show_keys` merged.

## Success Gates
- ⬜ `docs_and_e2e` merged; `tests/e2e/*.sh` pass.

## Status
```mermaid
graph TD
    docs_and_e2e[Docs and e2e realignment]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `docs_and_e2e.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
