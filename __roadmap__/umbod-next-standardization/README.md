# umbod-next-standardization

## Context
Retires the drifted `umbod wake` command (a no-argument, all-topics STATUS mutator) and makes read-only `umbod next → umbod begin-cycle` the single operational cycle path. Depends only on `main` (greenfield refactor on `milestone/umbod-next-standardization`); produces a wake-free CLI plus realigned skill docs and setup routines, consumed by PIs and the cycle-running LLM. Full rationale: `/Users/hacker/.claude/plans/serialized-weaving-otter.md`.

## Goal
Standardize topic selection on `umbod next`; delete `wake`, the `auto_flip` mutation engine, and the dead FSM machinery; require explicit `umbod ack` for reactivation.

## Pre-conditions
- [ ] `milestone/umbod-next-standardization` branched from `main`
- [ ] `cargo test --release` green at branch HEAD (baseline)

## Success Gates
- ✅ `umbod wake --help` exits non-zero; `umbod next` / `begin-cycle` / `diff --help` exit 0 [run]
- ✅ `cargo test --release` and `cargo clippy` green [run]
- ✅ no `auto_flip`, `AutoFlipEvent`, or `Trigger::{LlmAsk,QuestionAnswered,IntentRevised,InboxReCycle}` in `src/` [static]
- ✅ every `umbod <verb>` cited in `SKILL.md`, `references/*`, `docs/cli.md`, `umbod-setup/references/*` passes `--help`; no doc references `umbod wake` [run]

## Status
```mermaid
graph TD
    shared_selection_predicate[Shared selection predicate]:::inprogress
    post_predicate[Post-predicate integration]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `shared_selection_predicate.md` | 📄 Leaf Task | 🔄 In Progress |
| `post_predicate/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
