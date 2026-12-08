# Handoff

## Context
Turns the working machinery from `rollout` into documents a stranger and a future agent can follow, then into a verified tree. Produces `CONTRIBUTING.md`, the rewritten release docs, the installable README and a verified milestone branch ready for a pull request.

## Goal
A reader can derive the commit vocabulary, the integration lanes and the release lifecycle from the repository's own documents.

## Pre-conditions
- [ ] `rollout/release_pipeline` merged: script, `cog.toml`, workflows and `Makefile` exist
- [ ] `packaging` merged: `plugin.spec.json` and both manifests exist

## Success Gates
- ✅ `CONTRIBUTING.md` carries the four lifecycle sections
- ✅ No document describes a local release command as the way to cut a release
- ✅ `README.md` states the real install commands, the Rust prerequisite, the layout and which ecosystems were verified
- ✅ No document references a path from the vanished `async_work_style` checkout

## Status
```mermaid
graph TD
    policy_docs[Policy Docs]:::done
    delivery[Delivery]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `policy_docs.md` | 📄 Leaf Task | ✅ Done |
| `delivery/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
