# Identity wiring

## Context
Consumes the resolvers from `identity_module` and threads them into the command handlers. Three parallel leaves split along disjoint file boundaries — PI command files, the LLM cycle path, and the inbox-ack handler. Produces the wired behavior that the `integration/` tier then verifies and documents.

## Goal
Replace every hardcoded `Signature::now("wkas", …)` with a role-resolved signature and add the `--author` override to all commit-producing commands.

## Pre-conditions
- [ ] `identity_module` done — `pi_signature`, `agent_signature`, `AuthorOverride` available

## Success Gates
- ✅ No hardcoded `git2::Signature::now("wkas", …)` remains in any command/helper commit path
- ✅ All 10 commit-producing commands accept `--author`
- ✅ `cargo build` + existing suite green after all three leaves land

## Status
```mermaid
graph TD
    pi_commands[PI command authorship]:::inprogress
    llm_cycle[LLM cycle authorship]:::planned
    llm_inbox_ack[LLM inbox-ack authorship]:::planned
    integration[Integration]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `pi_commands.md` | 📄 Leaf Task | 🔄 In Progress |
| `llm_cycle.md` | 📄 Leaf Task | ⬜ Planned |
| `llm_inbox_ack.md` | 📄 Leaf Task | ⬜ Planned |
| `integration/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
