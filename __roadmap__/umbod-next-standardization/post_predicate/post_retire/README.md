# Post-retire cleanup

## Context
Post-wake-retirement cleanup and display-integrity level. Depends on `retire_wake_autoflip`. Contains two parallel leaves (FSM/doc cleanup; derive-blocked display) then the docs/tests level.

## Goal
Remove dead FSM machinery and guarantee no display silently loses blocked-ness now that `Blocked` is no longer a persisted state.

## Pre-conditions
- [ ] `retire_wake_autoflip` merged; suite green

## Success Gates
- ✅ no dead `Trigger` variants remain; `umbod show` / `umbod questions` derive blocked-ness from open hard questions; suite green [run]

## Status
```mermaid
graph TD
    fsm_and_blocked_cleanup[FSM + blocked cleanup]:::inprogress
    derive_blocked_display[Derive-blocked display]:::inprogress
    post_code[Post-code docs + tests]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `fsm_and_blocked_cleanup.md` | 📄 Leaf Task | 🔄 In Progress |
| `derive_blocked_display.md` | 📄 Leaf Task | 🔄 In Progress |
| `post_code/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
