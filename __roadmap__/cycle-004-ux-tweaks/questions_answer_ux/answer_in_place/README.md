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
    answer_questions_in_place[Answer questions in place]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `answer_questions_in_place.md` | 📄 Leaf Task | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `answer_questions_in_place.md` | claude/romantic-ardinghelli-935150 | 8 | 7a97b15 S1 tests (red); 06ba67c S2 set_answer; ed747de S3 CLI; 8313706 S4 handler+matrix; ad2f523 S5 docs; verifier fixes 729f07a (drop double-parse), 0d2d783 (conflict test), 94dd6f1 (exit-code docs). Suite green, clippy clean; full error matrix exercised on a live fixture. |
