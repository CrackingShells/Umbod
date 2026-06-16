# Integration

## Context
Runs after all three `wiring/` leaves land, so it verifies and documents the unified authorship surface. Two parallel leaves: integration tests locking the full attribution matrix, and the docs describing the model for PI and agent operators.

## Goal
Lock the role-aware authorship behavior with tests and document it for users.

## Pre-conditions
- [ ] `pi_commands`, `llm_cycle`, `llm_inbox_ack` all done

## Success Gates
- ✅ `cargo test --test cmd_identity` green; `cargo clippy --all-targets -- -D warnings` clean
- ✅ `docs/cli.md` documents the authorship model, precedence, and `--author` on all 10 commands

## Status
```mermaid
graph TD
    identity_tests[Identity attribution tests]:::inprogress
    docs_update[Authorship docs]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `identity_tests.md` | 📄 Leaf Task | 🔄 In Progress |
| `docs_update.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
