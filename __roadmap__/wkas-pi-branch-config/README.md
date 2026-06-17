# wkas-pi-branch-config

## Context
`wkas` hardcodes `main` as the PI working branch: the HEAD-gate on every PI mutating command, the two cycle-boundary merges, and `init` all assume `main`. This breaks repos where `main` is protected (PR-only) and local integration happens on `dev`. This campaign makes the PI working branch configurable per-repo via git config `wkas.pi.branch`, defaulting to `main` so existing repos are unaffected. The `resolver` leaf lays the foundation (the `working_branch` reader + a generalized HEAD gate); `wiring/` threads it into `init` and the cycle merges; `wiring/integration/` locks behavior with tests and updates the docs.

## Goal
Resolve the PI working branch from git config `wkas.pi.branch` (default `main`) at every site that currently hardcodes `main`.

## Pre-conditions
- [ ] Rust toolchain available; `cargo build` green on the current tree
- [ ] Working from `skills/working-async/scripts/wkas`
- [ ] Decisions locked: git-config-only surface, key `wkas.pi.branch`, `init` gated like other PI commands

## Success Gates
- ✅ Full `cargo test` + `cargo clippy --all-targets -- -D warnings` green
- ✅ With `wkas.pi.branch=dev` set, PI commands and cycle merges operate on `dev`; with no config, all behavior is identical to today (default `main`)
- ✅ No `assert_head_on_main` symbol and no hardcoded `"main"` branch literal remain in the gate or the two merge call sites
- ✅ Docs name the `wkas.pi.branch` key and its default

## Status
```mermaid
graph TD
    resolver[Resolver and gate]:::done
    wiring[Branch wiring]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `resolver.md` | 📄 Leaf Task | ✅ Done |
| `wiring/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
