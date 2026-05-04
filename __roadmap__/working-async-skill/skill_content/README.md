# SKILL.md and reference docs

## Context

Authors the markdown content of the `working-async` skill: SKILL.md (entry point with team-leader methodology section + build-bootstrap paragraph) plus six reference docs covering folder spec, cycle protocol, git discipline, honesty contract, verifier mandate, and CLI command reference. All seven files are independent — parallel siblings — and do not depend on the Rust CLI being built (they describe the protocol, which is fully specified in the design plan).

## Reference Documents

- [R01 design plan](../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Source for all skill content.
- [R02 reporting SKILL precedent](../../../skills/reporting/SKILL.md) — House-style reference for SKILL.md frontmatter and core-contract structure.

## Goal

Deliver `skills/working-async/SKILL.md` and six reference docs under `skills/working-async/references/`, all stylistically aligned with sibling skills and ready to ship.

## Pre-conditions

- [ ] Design plan is the source of truth (no design decisions made here)
- [ ] User authoring `writing-reports` extension separately — content here references reports generically, never by specific type name

## Success Gates

- ✅ `skills/working-async/SKILL.md` exists with valid frontmatter (name, description), team-leader methodology subsection, and a build-bootstrap paragraph telling the LLM how to invoke `cargo build --release` if `wkas` is not on PATH
- ✅ Six reference docs exist at `skills/working-async/references/`: `folder-spec.md`, `cycle-protocol.md`, `git-discipline.md`, `honesty-contract.md`, `verifier-mandate.md`, `wkas-cli.md`
- ✅ No mention of Cowork, OpenClaw, or any specific runtime in any of these files (product-neutral)
- ✅ All references between files use relative paths and resolve correctly

## Status
```mermaid
graph TD
    skill_md[skill_md]:::planned
    ref_folder_spec[ref_folder_spec]:::planned
    ref_cycle_protocol[ref_cycle_protocol]:::planned
    ref_git_discipline[ref_git_discipline]:::planned
    ref_honesty_contract[ref_honesty_contract]:::planned
    ref_verifier_mandate[ref_verifier_mandate]:::planned
    ref_wkas_cli[ref_wkas_cli]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `skill_md.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_folder_spec.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_cycle_protocol.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_git_discipline.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_honesty_contract.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_verifier_mandate.md` | 📄 Leaf Task | ⬜ Planned |
| `ref_wkas_cli.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
