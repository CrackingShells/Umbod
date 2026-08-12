# umbod-questions-crud

## Context
Overhaul of the `umbod questions` subsystem for v0.8.0: full CRUD on questions, combinable pattern filters, and truthful transition messaging. Motivated by four concrete failures — worker agents cannot revise or retract a question after finding contradictory information; the PI cannot dismiss a moot question or discard an answer; the filter flags are exact-match-only, cannot be combined, and never show answers; and every answer write prints the hardcoded `(open → answered)` even when false. The campaign strips-and-rebuilds the question mutation path behind one `apply_mutation` entry point, splits `umbod questions` into a read-only dashboard while moving all mutation to `umbod answer` (PI) and `umbod ask` (agent), and introduces a third `dismissed` status persisted as a tombstone line plus strikethrough. Consumes the current `src/questions.rs` model and the render-from-model UX layer; produces the v0.8.0 CLI surface, updated skill docs, and a new e2e scenario. Full design: `__canons__`-adjacent plan at `.claude/plans/this-is-a-session-peppy-snowglobe.md`.

## Goal
Ship `umbod` v0.8.0: questions CRUD + combinable filtering + accurate transition messaging, with `dismissed` as a first-class status honoured everywhere a question gates the FSM.

## Pre-conditions
- [ ] Environment contract verified: `cargo locate-project` at `skills/umbod/scripts/umbod` inside this worktree resolves to that path, distinct from the `~/.claude` symlink target (measured PASS before authoring).
- [ ] Working branch is `claude/umbod-questions-crud-filtering-864c01`; `git status` clean at campaign start.
- [ ] `src/questions.rs:704` still defines `set_answer` and `src/commands/shared/questions.rs:745` still emits the hardcoded `(open → answered)` — the premises the strip depends on.

## Success Gates
- ✅ `cargo build --release && cargo clippy --all-targets -- -D warnings && cargo test --no-fail-fast` all green at campaign close.
- ✅ `umbod questions` is read-only; `--open`/`--answered`/`--all` retired (exit 2); `--topic/-t`, `--id/-i`, `--status`, `--show` combine freely.
- ✅ `umbod answer` and `umbod ask` mutation verbs exist under one shared grammar; every mutation reports an accurate `from → to` transition in human and JSON.
- ✅ A dismissed question is excluded from `count_open*`, `umbod next` eligibility, and the derived `blocked` overlay; an agent `--withdraw` does not reset the stall counter.
- ✅ Docs, e2e scripts, and the `help_smoke` subcommand-count guard all realigned to the new surface.

## Gotchas
- `~/.claude/skills/umbod` symlinks to the **main** checkout; every implementer must build/test at the worktree's own `skills/umbod/scripts/umbod` or their evidence measures the wrong tree.
- CHANGELOG regeneration + `Cargo.toml` version bump + annotated tag are a post-merge release step on `main`, NOT a roadmap leaf.
- Under heavy fleet load, relaunch a failed agent stepping Sonnet 5 → Opus 4.6 → Sonnet 4.6; a transport failure is never a spec defect or a verification verdict.

## Status
```mermaid
graph TD
    model_rebuild[Model rebuild: dismissal + apply_mutation]:::planned
    resolution_helpers[Resolution helpers: matcher + topic-from-HEAD]:::planned
    commands[Commands: CLI surface]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `model_rebuild.md` | 📄 Leaf Task | ⬜ Planned |
| `resolution_helpers.md` | 📄 Leaf Task | ⬜ Planned |
| `commands/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
