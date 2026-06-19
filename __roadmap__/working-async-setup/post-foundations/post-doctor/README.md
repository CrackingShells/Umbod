# Post-Doctor

## Context
Runs after `wkas doctor` (A-2) exists. Holds two children that both depend only on A-2 and run in parallel: the doctor-state tests (A-4) and the whole Track B setup-skill subgraph. A-4 hardens the doctor surface; `setup-skill/` builds the skill that consumes A-2's `doctor` and A-0's verb-surface check.

## Reference Documents
- [R01 Approved plan §Track A · A-4 and §Track B](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the four doctor states to test; Track B depends only on A-2
- [R10 wkas tests suite](../../../../skills/working-async/scripts/wkas/tests) — the existing test conventions A-4 must match (cmd_* integration tests, tempfile repos)

## Goal
With `wkas doctor` in place, harden it with state tests (A-4) and build the working-async-setup skill (Track B) in parallel.

## Pre-conditions
- [ ] `doctor.md` (A-2) is done — `wkas doctor` exists, exits 0 fresh / non-zero stale, conforms to the UX canon

## Success Gates
- ✅ All children (`doctor-tests.md`, `setup-skill/`) are done [static]

## Status
```mermaid
graph TD
    doctor-tests[A-4 Doctor State Tests]:::inprogress
    setup-skill[Track B — working-async-setup Skill]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `doctor-tests.md` | 📄 Leaf Task | 🔄 In Progress |
| `setup-skill/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
