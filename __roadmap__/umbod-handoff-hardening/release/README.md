# Release v0.5.2 and follow-up

## Context
Runs after `durable_begin_flip` and `atomic_finish_cycle` are implemented,
verified, and integrated onto the branch. Lands the v0.5.2 release metadata and
captures the deferred `wake` follow-up so it isn't lost.

## Goal
Ship v0.5.2 and durably track the out-of-scope `wake` uncommitted-flip work.

## Pre-conditions
- [ ] N1 (`durable_begin_flip`) and N2 (`atomic_finish_cycle`) integrated; full `cargo test` green.

## Success Gates
- ✅ `Cargo.toml` == `0.5.2`; `CHANGELOG.md` has a `## [0.5.2]` section; `cargo build --release` succeeds.
- ✅ `wake` observation report exists under `__reports__/umbod-cli/`; macOS reminder present on the Umbod list.

## Status
```mermaid
graph TD
    release_and_notice[Version bump, CHANGELOG, wake observation report + reminder]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `release_and_notice.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
