# Install-aware doctor

## Context
Level 2 of `umbod-publish-crates-io`. It starts once `package_the_crate` is merged, because it adds dependencies to the `Cargo.toml` that leaf finalised. It produces the install-aware `umbod doctor` and, one level deeper, the docs and pipeline that describe and ship it.

## Goal
`umbod doctor` reports how it was installed and behaves correctly for a registry install, a local build and an unknown source.

## Pre-conditions
- [ ] `package_the_crate` is `done` and merged into the integration branch
- [ ] `cargo test --locked` passes on the integration branch before the first edit

## Success Gates
- ✅ `install_aware_doctor` is `done`, adversarially verified, and merged
- ✅ `make test` and `make docs` exit 0 on the integration branch [run]

## Status
```mermaid
graph TD
    install_aware_doctor[Install-aware doctor]:::planned
    docs[Install docs]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `install_aware_doctor.md` | 📄 Leaf Task | ⬜ Planned |
| `docs/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
