# cycle-004-ux-tweaks

## Context
The `working-async` skill is in production use; this campaign collects small PI-facing `wkas` UX tweaks discovered during real use. Milestone 1 (`questions_answer_ux/`) streamlines how the PI views and answers questions. Future tweaks attach as parallel sibling milestone directories. Depends on a green `main`; produces refinements to the `wkas` CLI surface, docs, and references under `skills/working-async/`.

## Goal
Make `wkas questions` the single command that both shows questions (per-topic digest by default, flat table when filtered) and answers them in place, and remove the redundant `wkas asks`.

## Pre-conditions
- [ ] `wkas` builds cleanly on `main` (`cargo build --release` from `skills/working-async/scripts/wkas/`)
- [ ] `cargo test --release` is green on `main`

## Success Gates
- ✅ `wkas asks` no longer exists; `wkas questions` renders the digest by default and the flat table under any read filter
- ✅ `wkas questions --topic <t> --id <Q-NNN> --answer "..."` writes the answer in place with auto-signature, honoring `--overwrite`/`--append`
- ✅ `cargo test --release` and `cargo clippy --all-targets -- -D warnings` pass across `wkas`
- ✅ `SKILL.md`, `references/`, and `docs/cli.md` reference only `wkas questions` (no `wkas asks`)

## Status
```mermaid
graph TD
    questions_answer_ux[Questions view + answer UX]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `questions_answer_ux/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `questions_answer_ux/` | claude/romantic-ardinghelli-935150 | 14 | Milestone 1 complete: both leaves done and independently verified. `wkas asks` removed (digest folded into `wkas questions`); `wkas questions --answer` in-place answering added. Suite green, clippy clean. |
