# Integration

## Context
Final tier: with `resolver` and `wiring` landed, lock the configurable-branch behavior with integration tests and bring the PI-facing docs into line. The two leaves touch disjoint files (test crates vs. markdown docs) and run in parallel.

## Goal
Prove the configured branch flows through gate, init, and both merges; document the `wkas.pi.branch` key.

## Pre-conditions
- [ ] `init_gating` and `cycle_merges` done; `cargo build` green

## Success Gates
- ✅ `cargo test` + `cargo clippy --all-targets -- -D warnings` green
- ✅ Tests assert both the default (`main`) and configured (`dev`) branch paths across gate, init, and the cycle merges
- ✅ `cli.md`, `git-discipline.md`, and `SKILL.md` name `wkas.pi.branch` and its `main` default

## Status
```mermaid
graph TD
    branch_config_tests[Branch-config tests]:::done
    docs_update[Docs update]:::done
    docs_alignment[Docs alignment (A1)]:::amendment
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `branch_config_tests.md` | 📄 Leaf Task | ✅ Done |
| `docs_update.md` | 📄 Leaf Task | ✅ Done |
| `docs_alignment.md` | 📄 Leaf Task | 🔵 Amendment |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|
| A1 | 2026-06-18 | `__reports__/wkas-pi-branch-config/A1-docs-alignment-gap.md` | `["docs_alignment"]` | Align all PI-working-branch `main` mentions across the docs with the new `wkas.pi.branch` config |

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
