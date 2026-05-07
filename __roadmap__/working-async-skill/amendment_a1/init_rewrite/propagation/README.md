# Phase 3: propagate to docs and tests

## Context

Phase 3 of amendment A1: propagate the corrected design from impl to docs and tests. The reference docs (`folder-spec.md`, `git-discipline.md`, `cycle-protocol.md`, `wkas-cli.md`) carry stale wording from the pre-A1 worktree model; the test suite still imports the dropped APIs and asserts pre-A1 invariants. This phase brings them into alignment so the verification walkthrough (Phase 4) can run against a coherent skill.

## Reference Documents

- [R01 gap analysis](../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — what was wrong and why
- [R02 architecture](../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design propagated by this phase

## Goal

Reference docs and test suite reflect post-A1 reality (`__threads__/<slug>/` on main, runtime-owned worktrees, `pi-ack(<slug>):` commits).

## Pre-conditions

- [ ] P1 + P2 done (impl is the source of truth that docs and tests describe)

## Success Gates

- ✅ `revise_references` and `update_tests` leaves both complete
- ✅ Full test suite passes; clippy clean
- ✅ No reference doc mentions `.wkas/worktrees/<slug>/` as a `wkas`-managed path

## Status
```mermaid
graph TD
    revise_references[Revise reference docs for runtime-managed worktrees]:::amendment
    update_tests[Update tests to assert PI files on main]:::amendment
    verification[Phase 4: walkthrough verification]:::amendment
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `revise_references.md` | 📄 Leaf Task | 🔵 Amendment |
| `update_tests.md` | 📄 Leaf Task | 🔵 Amendment |
| `verification/` | 📁 Directory | 🔵 Amendment |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
