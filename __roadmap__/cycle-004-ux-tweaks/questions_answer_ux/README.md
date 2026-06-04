# Questions view + answer UX

## Context
Milestone 1 of `cycle-004-ux-tweaks`. Streamlines the PI's question workflow: collapses the overlapping `wkas asks` / `wkas questions` read commands into one (digest default) and adds an in-place answer path so the PI no longer hand-edits `QUESTIONS.md`. The two leaves are sequential — both edit `src/cli.rs` (the `Questions` variant) and `src/commands/shared/questions.rs` (the handler), so `answer_in_place/` nests one level deeper than `consolidate_questions_dashboard.md` and runs after it.

## Goal
Deliver a single `wkas questions` command that shows questions (digest by default, table when filtered) and answers them in place, with `wkas asks` removed.

## Pre-conditions
- [ ] `cargo test --release` is green on `main`
- [ ] The design reference (the approved plan: Parts A/B, Error-handling table, No-`--force` decision) has been read

## Success Gates
- ✅ `consolidate_questions_dashboard.md` done: `wkas asks` gone, `wkas questions` digest-default + table-when-filtered, suite green
- ✅ `answer_in_place/` done: `wkas questions --answer` write path with refuse/`--overwrite`/`--append` + auto-signature, suite green
- ✅ Docs and references reference only `wkas questions`

## Status
```mermaid
graph TD
    consolidate_questions_dashboard[Consolidate questions dashboard]:::done
    answer_in_place[Answer in place]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `consolidate_questions_dashboard.md` | 📄 Leaf Task | ✅ Done |
| `answer_in_place/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `consolidate_questions_dashboard.md` | claude/romantic-ardinghelli-935150 | 6 | ab98bc2 S1 digest fold; 38ba962 S2 remove asks; 75be073 S3 tests; 1b1b0fb S4 docs; 89cef62 S5 regression; 874741c verifier fix (stale cli.md asks refs). Suite green, clippy clean. |
| `answer_in_place/` | claude/romantic-ardinghelli-935150 | 8 | wkas questions --answer write path; verified end-to-end (fill/refuse/overwrite/append, signature, full error matrix). See subdir Progress for commit list. |
