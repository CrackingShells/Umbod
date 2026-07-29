# Call-site migrations

## Context
Depends on both depth-1 leaves: `commit_scoped` must exist in `git_ops`, and `tests/common/` must provide the cleanliness assertion these migrations are verified with. Four call sites move onto the shared primitive — `ack` (the reported bug), `init` and `inbox-ack` (pure de-duplication, already correct), and `begin-cycle` (a second, separately reproduced defect). `finish-cycle` is deliberately NOT migrated; see its note below. Produces a crate where exactly one implementation of the scratch-index-commit pattern remains.

## Goal
Every caller that creates a protocol commit on `HEAD` routes through `git_ops::commit_scoped`, and each migration is independently verified before the next is accepted.

## Pre-conditions
- [ ] `git_ops::commit_scoped` merged, with its inline tests green
- [ ] `tests/common/` merged, with `assert_repo_clean_tracked` / `_untracked` and their self-test green
- [ ] `cargo test` green at the post-foundation tip

## Success Gates
- ⬜ `stage_workdir_path` (`init.rs`), `overlay_path_into_scratch` (`inbox_ack.rs`), and `ack.rs`'s inline overlay loop are all deleted
- ⬜ No `IndexEntry {` construction remains outside `git_ops.rs`
- ⬜ `begin-cycle` excludes an unrelated pre-staged file from its commit tree and leaves it staged
- ⬜ `finish_cycle::commit_close_cycle` carries a comment recording that the L3 gate is what makes its live-index shape safe
- ⬜ Every migrated command has a test asserting repository cleanliness immediately after it runs
- ⬜ `cargo test` ≥923 passed / 0 failed after each migration lands

## Status
```mermaid
graph TD
    e2e_scenario_harness[End-to-end bash scenario harness]:::planned
    ack_fix[ack: the phantom-dirty index fix]:::planned
    init_migration[init: de-duplicate onto commit_scoped]:::planned
    inbox_ack_migration[inbox-ack: de-duplicate onto commit_scoped]:::planned
    begin_cycle_scope_discipline[begin-cycle: stop sweeping pre-staged content]:::planned
    hardening[Hardening]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `e2e_scenario_harness.md` | 📄 Leaf Task | ⬜ Planned |
| `ack_fix.md` | 📄 Leaf Task | ⬜ Planned |
| `init_migration.md` | 📄 Leaf Task | ⬜ Planned |
| `inbox_ack_migration.md` | 📄 Leaf Task | ⬜ Planned |
| `begin_cycle_scope_discipline.md` | 📄 Leaf Task | ⬜ Planned |
| `hardening/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
