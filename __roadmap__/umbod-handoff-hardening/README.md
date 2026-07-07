# umbod-handoff-hardening

## Context
Fixes two confirmed cycle-handoff defects in umbod 0.5.1 (`7d8a741`), both
rooted in one invariant violation: *a persisted FSM state change must be
committed at the point of mutation, never left in the working tree to "ride" a
later commit.* Bug #1 (begin-cycle) and Bug #2 (finish-cycle) are independent
files and run in parallel; a release leaf lands the version bump + follow-up
tracking after both integrate. Ships as v0.5.2.

## Goal
Make cycle handoffs durable and finish-cycle re-run-safe against checkout and mid-flight crashes.

## Pre-conditions
- [ ] On branch `claude/sleepy-visvesvaraya-64176d` (umbod crate lives here).
- [ ] `cargo test` green on the crate before changes (baseline).

## Success Gates
- ✅ Both bug fixes landed with regression tests; full `cargo test` green.
- ✅ `cargo clippy --all-targets -- -D warnings` clean.
- ✅ `Cargo.toml` == `0.5.2`, `CHANGELOG.md` has `## [0.5.2]`, `cargo build --release` succeeds.
- ✅ `wake` follow-up captured (observation report + Umbod reminder).

## Status
```mermaid
graph TD
    durable_begin_flip[Durable begin-cycle pi-reviewed flip (Bug #1)]:::planned
    atomic_finish_cycle[Atomic finish-cycle: validate-before-write + reclaim (Bug #2)]:::planned
    release[Release v0.5.2 and follow-up]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `durable_begin_flip.md` | 📄 Leaf Task | ⬜ Planned |
| `atomic_finish_cycle.md` | 📄 Leaf Task | ⬜ Planned |
| `release/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
