# Harden: tests and docs

## Context
Runs after the behaviour change is on the integration branch. Two independent leaves in parallel — test coverage and documentation truth — then the release. The test leaf also closes a pre-existing gap R01 flagged: no test anywhere exercises `merge_no_ff` against a branch that is not currently checked out, which is precisely finish-cycle's shape.

## Goal
Pin the new behaviour with deterministic tests, remove every doc passage that now states the opposite, and ship the patch.

## Pre-conditions
- [ ] `finish_cycle_step` merged: `finish-cycle` realigns HEAD and `cargo build` is clean

## Success Gates
- ⬜ `cargo test` green with net-new tests covering HEAD position (default and configured branch), the not-checked-out merge shape, and the end-to-end "next PI command succeeds"
- ⬜ `grep` finds no surviving claim that finish-cycle leaves HEAD on the topic branch, and no `main`-hardcoded prose in the merge-back's doc comments
- ⬜ v0.7.1 on `main` with a synced `Cargo.lock` and a regenerated changelog entry

## Status
```mermaid
graph TD
    regression_suite[Regression suite for HEAD realignment]:::planned
    docs_alignment[Docs and reference alignment]:::planned
    release[Release]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `regression_suite.md` | 📄 Leaf Task | ⬜ Planned |
| `docs_alignment.md` | 📄 Leaf Task | ⬜ Planned |
| `release/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
