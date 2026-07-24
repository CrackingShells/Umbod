# umbod-worklog-inplace

## Context
Re-architects the cycle WORKLOG from a finish-time copy-in (via the `--worklog` flag) into a first-class, agent-owned source file that `begin-cycle` templates in place and `finish-cycle` seals. Eliminates the recurring P1 silent-data-loss footgun at its root and makes the intent-bearing docs (which already describe a live cycle-dir WORKLOG) accurate. Depends on nothing external; consumes the test-definition report at `__reports__/umbod-worklog-inplace/00-test_definition_v0.md`.

## Reference Documents
- [R01 test-definition](../../__reports__/umbod-worklog-inplace/00-test_definition_v0.md) — risk register + question-first test matrix governing all test leaves

## Goal
Make `cycles/cycle-NNN/WORKLOG.md` a writable, tracked file the agent edits in place; `finish-cycle` seals it (no copy-in, no `--worklog`), refuses if unauthored, and never lets reclaim delete it.

## Pre-conditions
- [ ] Plan approved (`~/.claude/plans/abundant-riding-squid.md`)
- [ ] Test-definition report materialized under `__reports__/umbod-worklog-inplace/`
- [ ] Working tree clean on the integration branch `claude/finish-cycle-worklog-loss-6fcf1b`

## Success Gates
- ✅ `umbod finish-cycle` no longer exposes `--worklog`; `cargo build && cargo clippy --all-targets` clean
- ✅ Full `cargo test` suite green, including the net-new regression tests from R01
- ✅ The original data-loss path is structurally impossible (master regression pin passes)
- ✅ `git cliff --bumped-version --include-path "skills/umbod/**"` → `v0.7.0`

## Status
```mermaid
graph TD
    begin_template[begin-cycle WORKLOG template asset + write/commit]:::inprogress
    finish[finish-cycle in-place model]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `begin_template.md` | 📄 Leaf Task | 🔄 In Progress |
| `finish/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
