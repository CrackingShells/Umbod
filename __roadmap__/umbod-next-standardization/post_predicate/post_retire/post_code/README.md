# Post-code docs + tests

## Context
Behavior-complete level. Depends on the code cleanup leaves (`fsm_and_blocked_cleanup` + `derive_blocked_display`). Contains parallel test realignment and doc rewrites, then routines + release deeper.

## Goal
Lock the code with an aligned test suite and rewrite user-facing docs to the `next → begin-cycle` path.

## Pre-conditions
- [ ] `fsm_and_blocked_cleanup` + `derive_blocked_display` merged; suite green

## Success Gates
- ✅ `cargo test --release` green with the realigned suite; skill + CLI docs describe `next → begin-cycle`; no `umbod wake` in docs [run]

## Status
```mermaid
graph TD
    test_realignment[Test realignment]:::inprogress
    skill_flow_docs[Skill flow docs]:::inprogress
    cli_reference_docs[CLI reference docs]:::inprogress
    post_docs[Post-docs routines]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `test_realignment.md` | 📄 Leaf Task | 🔄 In Progress |
| `skill_flow_docs.md` | 📄 Leaf Task | 🔄 In Progress |
| `cli_reference_docs.md` | 📄 Leaf Task | 🔄 In Progress |
| `post_docs/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
