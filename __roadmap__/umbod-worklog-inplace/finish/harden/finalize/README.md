# Tests, docs, release

## Context
The parallel finalize tier once the code spine is complete: net-new regression tests (`regression_suite`), the two disjoint doc leaves (`docs_intent`, `docs_reference`), and the release (`release`). The three leaf siblings touch disjoint files and can run in parallel; `release` runs last, on main after the merges.

## Goal
Verify the refactor with risk-driven tests, align all docs to the in-place model, and cut v0.7.0.

## Pre-conditions
- [ ] `safety_gates` merged into the integration branch (final behavior + contract fixed)

## Success Gates
- ✅ Regression suite + both doc leaves merged; `release` cuts v0.7.0 on main with a passing `git cliff --bumped-version` gate

## Status
```mermaid
graph TD
    regression_suite[Net-new adversarial regression tests]:::inprogress
    docs_intent[cycle-protocol + verifier-mandate docs]:::planned
    docs_reference[patterns/cli/folder/git-discipline docs]:::planned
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
| `regression_suite.md` | 📄 Leaf Task | 🔄 In Progress |
| `docs_intent.md` | 📄 Leaf Task | ⬜ Planned |
| `docs_reference.md` | 📄 Leaf Task | ⬜ Planned |
| `release/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
