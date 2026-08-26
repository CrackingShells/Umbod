# Independent Mechanical Fixes

## Context
Two fixes independent of the path-validation work in `path_validation/` and of each other: the reopen/state_change refusal exit-code bug, and a stale canon-path doc comment. Runs fully in parallel with `path_validation/`.

## Goal
Land both fixes with tightened test coverage for the exit-code contract.

## Pre-conditions
- [ ] `cd skills/umbod/scripts/umbod && cargo test --test cmd_state_transitions` passes on the current tip (baseline before tightening assertions)

## Success Gates
- ✅ `fix_canon_path_typo.md` and `fix_refusal_exit_codes.md` both done and merged to the integration branch

## Status
```mermaid
graph TD
    fix_canon_path_typo[Fix Canon Path Typo]:::done
    fix_refusal_exit_codes[Fix Refusal Exit Codes]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `fix_canon_path_typo.md` | 📄 Leaf Task | ✅ Done |
| `fix_refusal_exit_codes.md` | 📄 Leaf Task | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `fix_canon_path_typo.md` | task/fix-canon-path-typo | 1 | Merged `e90cfdc`. Mechanical, no verifier needed. |
| `fix_refusal_exit_codes.md` | task/fix-refusal-exit-codes | 2 | Merged `6aa5313`. Verified — holds up under attack, no functional defect. |
