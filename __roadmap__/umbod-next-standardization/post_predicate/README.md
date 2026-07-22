# Post-predicate integration

## Context
First integration level after the shared selection predicate lands. Depends on `shared_selection_predicate`; wraps the wake/auto_flip retirement and all downstream cleanup, docs, routines, and release.

## Goal
With selection consolidated into one read-only predicate, remove the now-redundant `wake` command and its mutation engine, then clean up and realign everything downstream.

## Pre-conditions
- [ ] `shared_selection_predicate` merged to the integration branch; suite green

## Success Gates
- ✅ all child nodes done; `umbod wake` gone from the CLI; `cargo test --release` green [run]

## Status
```mermaid
graph TD
    retire_wake_autoflip[Retire wake + auto_flip]:::inprogress
    post_retire[Post-retire cleanup]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `retire_wake_autoflip.md` | 📄 Leaf Task | 🔄 In Progress |
| `post_retire/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
