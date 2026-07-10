# umbod-init-start-status

## Context
`umbod init` scaffolds a new topic's `STATUS.md` with the hardcoded literal
`state: active`, so `umbod next` / `select_next_topic` (eligible = `active` |
`pi-reviewed`) can surface a brand-new topic to the working LLM agent before the PI
has acknowledged the intent or start inbox. This campaign flips the init start state
to `needs-pi-review` — an existing FSM state the selector already excludes — so the
topic becomes wake-eligible only after the PI acts (`umbod ack` → `pi-reviewed`, or a
PI intent/inbox edit that auto-flips `needs-pi-review → active` at wake). Sourced from
the *Umbod* reminder "start status of `umbod init` should be `needs-pi-review`".
No enum/FSM/command additions are needed; the machinery already exists (v0.5.2).
Integrated as a **refactor**. Ships as v0.5.3.

## Goal
Make a freshly-init'd topic wait for an explicit PI signal before it is pickable, by starting it in `needs-pi-review` instead of `active`.

## Pre-conditions
- [ ] `main` == current worktree HEAD (verified: `main..HEAD` = 0); umbod crate baseline v0.5.2 with `NeedsPiReview` machinery present on `main`.
- [ ] Baseline `cargo test` green at `skills/umbod/scripts/umbod` before changes.

## Success Gates
- ✅ `umbod init <slug>` writes `state: needs-pi-review` in the scaffolded `STATUS.md`; `umbod next` excludes it with the `needs-pi-review (run \`umbod ack\`)` reason; after `umbod ack`, the topic is wake-eligible.
- ✅ Full `cargo test` green + `cargo clippy --all-targets -- -D warnings` clean at the crate.
- ✅ No doc prose asserts a fresh topic starts `active`/is immediately pickable; the new needs-pi-review onboarding note is present in `docs/cli.md`.
- ✅ `Cargo.toml` == `0.5.3`; `cargo build --release` succeeds; CHANGELOG updated if present.

## Status
```mermaid
graph TD
    l1-flip-init-state[Flip umbod init start state to needs-pi-review]:::planned
    l2-sync-onboarding-docs[Sync onboarding docs to needs-pi-review start]:::planned
    finalize[Finalize: version bump]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `l1-flip-init-state.md` | 📄 Leaf Task | ⬜ Planned |
| `l2-sync-onboarding-docs.md` | 📄 Leaf Task | ⬜ Planned |
| `finalize/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
