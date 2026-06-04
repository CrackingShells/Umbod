# Answer in place

## Context
Second (deeper) leaf of `questions_answer_ux/`. Runs after `consolidate_questions_dashboard.md` because it extends the same `Questions` CLI variant and `shared/questions.rs` handler that consolidation reshapes. Adds the in-place answer write path on top of the unified command.

## Goal
Let the PI answer a question via `wkas questions --topic <t> --id <Q-NNN> --answer "..."` — atomic block edit with refuse/`--overwrite`/`--append` policy and auto-signature.

## Pre-conditions
- [ ] `consolidate_questions_dashboard.md` is done (the unified `wkas questions` command exists)
- [ ] `cargo test --release` is green

## Success Gates
- ✅ Fill-open / refuse / `--overwrite` / `--append` all behave per the plan's Error-handling table, with `— PI, <date>` signatures
- ✅ `cargo test --release` green; `docs/cli.md` and `folder-spec.md` §2/§6 document the new flow

## Status
```mermaid
graph TD
    answer_questions_in_place[Answer questions in place]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `answer_questions_in_place.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
