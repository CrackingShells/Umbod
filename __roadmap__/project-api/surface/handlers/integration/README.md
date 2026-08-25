# Integration (e2e + docs)

## Context
Final phase, after all three handlers land. `e2e_suite` extends the bash harness and adds Rust integration tests covering the full command surface + cross-leaf rooting seam; `docs_regen` regenerates the generated `docs/cli.md` and updates skill prose. Consumes every prior leaf; produces the shippable, documented, test-covered feature.

## Goal
Cover the project API end-to-end (bash e2e + Rust integration) and regenerate all invalidated docs.

## Pre-conditions
- [ ] `root_resolution`, `project_command`, `discover_command` all merged and green

## Success Gates
- ✅ New e2e scenario + `cmd_project.rs`/`cmd_discover.rs` pass; existing suite unchanged
- ✅ `cargo run --example regen_docs -- --check` green; `tests/help_smoke.rs` green; SKILL/references updated

## Status
```mermaid
graph TD
    e2e_suite[e2e + integration tests]:::inprogress
    docs_regen[Docs regen + skill prose]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `e2e_suite.md` | 📄 Leaf Task | 🔄 In Progress |
| `docs_regen.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
