# Rollout

## Context
Release machinery: consumes the plugin manifests from `packaging` and the root `cliff.toml` from `release_scope`, and produces the single release script, the commit checker, the two CI workflows and the `Makefile` targets that `handoff` documents and `landing` runs.

## Goal
Every release is cut by one script that CI runs after a merge, and every gate that guards it is discoverable locally.

## Pre-conditions
- [ ] `packaging` merged into the milestone branch: both manifests exist and agree with `Cargo.toml`
- [ ] `release_scope` merged: `cliff.toml` and `CHANGELOG.md` sit at the repository root
- [ ] `git-cliff` 2.13.1 available locally for the dry runs

## Success Gates
- ✅ `python3 tools/release.py --dry-run` reports either `nothing to release` or a `next vX.Y.Z` line and writes nothing
- ✅ `cog.toml` parses and declares the same types `cliff.toml` parses, plus `[git_hooks.commit-msg]`
- ✅ Both workflow files parse as YAML, every `uses:` is SHA-pinned, and `release` is the only job holding `contents: write`
- ✅ `make -n test|check|docs|hooks|release-dry` each print their command

## Status
```mermaid
graph TD
    release_pipeline[Release Pipeline]:::done
    handoff[Handoff]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `release_pipeline.md` | 📄 Leaf Task | ✅ Done |
| `handoff/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
