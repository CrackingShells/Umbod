# wkas redesign chain

## Context
Sequential chain for every change to the `wkas` source tree, organized so each leaf owns a disjoint slice of `src/`, `tests/`, and `docs/`. Depth ordering — PI alignment first, hook redesign second, cycle merge pair third, verification last — keeps `validate.rs`, `git_ops.rs`, `precommit_e2e.rs`, and `cli.md` race-free across leaves. The leaf at each depth owns its files outright; subsequent leaves only ADD new functions or new sections, not edit lines the prior leaf wrote.

## Reference Documents
- [R01 wkas src tree](../../../skills/working-async/scripts/wkas/src/) — all source files the chain mutates
- [R02 wkas tests tree](../../../skills/working-async/scripts/wkas/tests/) — fixtures and regression suites
- [R03 cli.md](../../../skills/working-async/scripts/wkas/docs/cli.md) — CLI reference each leaf amends in its own section

## Goal
Land all five wkas redesigns in a race-free order so cycle-4 can validate them end-to-end.

## Pre-conditions
- [ ] `cargo test --release` green on `main`
- [ ] No outstanding source-tree edits to the wkas crate

## Success Gates
- ✅ All four nodes in this subtree complete in BFS order: `pi_branch_alignment` → `after_pi/hook_redesign` → `after_pi/after_hook/cycle_merge_pair` → `after_pi/after_hook/after_merge/fire_cycle_4`
- ✅ `cargo test --release` is green after each leaf
- ✅ No leaf reports a merge conflict caused by a sibling-depth leaf (the structure forbids them at the same depth)

## Status
```mermaid
graph TD
    pi_branch_alignment[PI branch-alignment enforcement]:::inprogress
    after_pi[Hook redesign gate]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `pi_branch_alignment.md` | 📄 Leaf Task | 🔄 In Progress |
| `after_pi/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
