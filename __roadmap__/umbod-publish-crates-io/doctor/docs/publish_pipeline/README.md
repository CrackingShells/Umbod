# Publish pipeline

## Context
Level 4 of `umbod-publish-crates-io`, the last. Merging it is the go switch: until it lands, nothing can publish. It starts only after the PI sanctions `install_docs`, and ends with the PI's guided bootstrap.

## Goal
CI publishes each release to crates.io through Trusted Publishing, idempotently, and a packaging break fails the pull request rather than the release.

## Pre-conditions
- [ ] `install_docs` is `done`, merged, and sanctioned by the PI in chat
- [ ] `make package` exists on the integration branch

## Success Gates
- ✅ `ci_trusted_publish` is `done`, adversarially verified, and merged
- ✅ The guided bootstrap is complete: first publish, trusted publisher configured, `crates-io` environment created, `PUBLISH_CRATE` set, and a dispatched run reports the version already published [static]

## Status
```mermaid
graph TD
    ci_trusted_publish[CI trusted publish]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `ci_trusted_publish.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
