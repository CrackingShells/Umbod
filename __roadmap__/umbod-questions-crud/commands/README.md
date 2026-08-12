# Commands: CLI surface

## Context
The CLI-surface level of the campaign. Depends on both L1 leaves: `model_rebuild` (the `QuestionStatus`/`Dismissal`/`apply_mutation` API) and `resolution_helpers` (the pattern matcher + `topic_slug_from_head`). Produces the v0.8.0 command surface — read-only `umbod questions`, the new `umbod answer` verb, the extended `umbod ask`, and the 3-valued-status ripple across `state.rs`/`selection.rs`/`validate.rs`/`show.rs`. The three leaf siblings here run in parallel (region-disjoint files); `close_out/` at the next depth consumes all three.

## Goal
Build the rebuilt CLI surface and close the 3-way-status ripple, on top of the L1 model and helpers.

## Pre-conditions
- [ ] `model_rebuild` and `resolution_helpers` merged to the integration branch and green.
- [ ] `apply_mutation`, `QuestionStatus`, `Dismissal` exist in `src/questions.rs`; `matcher::resolve_topic_pattern` and `git_ops::topic_slug_from_head` exist.

## Success Gates
- ✅ All three leaves merged; `cargo build --release && cargo test --no-fail-fast` green.
- ✅ `umbod questions` read-only with combinable `-t/-i/--status/--show`; `umbod answer` and `umbod ask` mutation verbs live with truthful transitions.
- ✅ Dismissed questions excluded from `count_open*`/selection/`blocked` overlay; agent `--withdraw` does not reset the stall counter.

## Gotchas
- `questions_surface` and `ask_crud` both edit `src/cli.rs`/`src/main.rs` but in region-disjoint variants (`Questions`+`Answer` vs `Ask`, separated by the LLM-cycle block) — parallel-safe, but the coordinator re-verifies after each rebase.
- `ripple_integrity` touches zero CLI files; its seam with the others is only `Question::status()` semantics, checked at level close by the coordinator's integration review.

## Status
```mermaid
graph TD
    questions_surface[Questions read-only + answer verb]:::inprogress
    ask_crud[Ask CRUD: revise/withdraw/priority]:::inprogress
    ripple_integrity[Ripple integrity: status + stall-brake]:::inprogress
    close_out[Close-out: e2e + docs]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `questions_surface.md` | 📄 Leaf Task | 🔄 In Progress |
| `ask_crud.md` | 📄 Leaf Task | 🔄 In Progress |
| `ripple_integrity.md` | 📄 Leaf Task | 🔄 In Progress |
| `close_out/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
