# HEAD realignment in finish-cycle

## Context
Consumes the branch-generic `checkout_branch` primitive landed by `checkout_helper` and applies it at the one site that needs it: the end of finish-cycle's merge-back. Produces the behaviour change itself, then hardens it with tests, docs, and a release.

## Goal
Wire the realignment into finish-cycle's merge-back and make the change defensible — covered by regression tests, described accurately in the docs, and shipped as v0.7.1.

## Pre-conditions
- [ ] `checkout_helper` merged: `crate::git_ops::checkout_branch` exists and `cargo test --test cmd_begin_cycle` is green

## Success Gates
- ⬜ `finish-cycle` realigns HEAD on every successful merge-back arm, on both the fresh and the conflict-resume path
- ⬜ Net-new regression tests pin HEAD's position after `finish-cycle` and the not-currently-checked-out merge shape
- ⬜ Docs and reference prose no longer contradict the new behaviour
- ⬜ v0.7.1 tagged with a regenerated `CHANGELOG.md`

## Status
```mermaid
graph TD
    finish_cycle_step[Realign inside the merge-back]:::planned
    harden[Harden: tests and docs]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `finish_cycle_step.md` | 📄 Leaf Task | ⬜ Planned |
| `harden/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
