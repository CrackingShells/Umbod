# wkas-commit-identity

## Context
`wkas` hardcodes every commit to a single synthetic identity `wkas <wkas@invalid.local>`, a leftover from manual operation. This campaign makes commit authorship role-aware: PI-command commits carry the PI's git identity, LLM-command commits carry the agent's runtime-supplied identity, and the synthetic `wkas` survives only as the unconfigured fallback. Consumed by anyone reading the research trace via `git log`.

## Goal
Attribute every `wkas`-made commit to the role of the command that created it (PI → `user.*`; LLM → `wkas.agent.*`/`--author`; fallback → `wkas`).

## Pre-conditions
- [ ] Rust toolchain available; `cargo build` green on the current tree
- [ ] Working from `skills/working-async/scripts/wkas`

## Success Gates
- ✅ Full `cargo test` + `cargo clippy --all-targets -- -D warnings` green
- ✅ Smoke: PI commands show the configured `user.*` author; cycle/inbox-ack commits show the `wkas.agent.*` (or `--author`) identity; `wkas` appears only when no identity is configured
- ✅ Docs name all 10 `--author`-bearing commands and the resolution precedence

## Status
```mermaid
graph TD
    identity_module[Identity module]:::done
    wiring[Identity wiring]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `identity_module.md` | 📄 Leaf Task | ✅ Done |
| `wiring/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
