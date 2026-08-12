# Close-out: e2e + docs

## Context
The final depth of the campaign, consuming the finished v0.8.0 command surface from all three L2 leaves. Two independent parallel leaves: `e2e_session` adds the cross-process PI+agent scenario that unit tests cannot reach, and `docs_realignment` rewrites every doc that describes the old grammar. Disjoint artifact types (bash script vs prose), zero file overlap — genuinely parallel. Also the campaign's designated **amendment site**: kept shallow so deferred work (validate strike auto-fix, `find_topic` consolidation) can slot in as siblings here without restructuring `done` nodes.

## Goal
Prove the whole surface end-to-end across the process boundary and realign every doc and executable reference to the new grammar.

## Pre-conditions
- [ ] `questions_surface`, `ask_crud`, `ripple_integrity` all merged and green.
- [ ] `umbod answer --help` and `umbod ask --help` exit 0 on the built binary (proves the verbs are actually present, not just planned).

## Success Gates
- ✅ `bash tests/e2e/06_questions_answer_dismiss.sh <bin>` exits 0 and is registered in `tests/e2e_scenarios.rs`.
- ✅ No positional `umbod ask <topic> "..."` remains in any doc or e2e script; `docs/cli.md` §questions/§ask match the shipped surface; every documented verb passes `--help`.
- ✅ `cargo test --no-fail-fast` green with the new e2e scenario included.

## Status
```mermaid
graph TD
    e2e_session[E2E: PI+agent answer/dismiss session]:::inprogress
    docs_realignment[Docs realignment]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `e2e_session.md` | 📄 Leaf Task | 🔄 In Progress |
| `docs_realignment.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
