# Cross-Reference Consistency Gate

## Context
The verification gate that runs one level deeper than the five parallel authoring leaves. SKILL.md cross-references the three references and the INTENT template; those leaves were authored in parallel, so this gate (per the "parallel siblings + verification gate" pattern) checks the cross-references actually resolve and that every `wkas` verb mentioned in the authored artifacts matches the live `wkas --help` surface. It runs only after all five authoring leaves are done.

## Reference Documents
- [R12 dirtree-authoring §Dependency Signals](/Users/hacker/.claude/skills/managing-roadmaps/references/dirtree-authoring.md) — the parallel-siblings + verification-gate pattern this node realizes
- [R01 Approved plan §A7 + §Three hazards (verb-drift)](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the per-verb wkas <verb> --help check
- [R05 wkas CLI reference](/Users/hacker/Documents/explore/async_work_style/skills/working-async/scripts/wkas/docs/cli.md) — the verb surface to validate against

## Goal
Verify SKILL.md's links and terms agree with the references and INTENT template, and that all referenced `wkas` verbs exist on the live CLI.

## Pre-conditions
- [ ] All five authoring leaves (`skill-md.md`, `setup-interview.md`, `routine-prompt.md`, `preflight.md`, `intent-template.md`) are done

## Success Gates
- ✅ Every `references/…` / `assets/…` link in SKILL.md resolves to an existing file [run]
- ✅ Every `wkas <verb>` mentioned in the authored artifacts passes `wkas <verb> --help` (exit 0) on the live CLI [run] [behavioral]

## Status
```mermaid
graph TD
    consistency-gate[SKILL.md ↔ References Consistency Gate]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `consistency-gate.md` | 📄 Leaf Task | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
