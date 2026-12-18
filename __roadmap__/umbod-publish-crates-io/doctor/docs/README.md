# Install docs

## Context
Level 3 of `umbod-publish-crates-io`. It depends on the doctor output being final, because the skill and README text quotes it. It holds the install docs, then the publish pipeline one level deeper.

## Goal
Every place that tells a person or an agent how to install umbod says `cargo install umbod --locked` first, and the PI has sanctioned the wording.

## Pre-conditions
- [ ] `install_aware_doctor` is `done` and merged
- [ ] `umbod doctor --help` on the integration branch shows the offline flag

## Success Gates
- ✅ `install_docs` is `done` and merged
- ✅ The PI sanctioned the install docs in chat before `publish_pipeline` started [static]

## Status
```mermaid
graph TD
    install_docs[Install docs and the missing-binary path]:::inprogress
    publish_pipeline[Publish pipeline]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `install_docs.md` | 📄 Leaf Task | 🔄 In Progress |
| `publish_pipeline/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
