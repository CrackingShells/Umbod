# B-1 Skill Authoring

## Context
B-1 — authoring the skill's artifacts. The five leaves are the SKILL.md orchestrator spine plus the three references (setup-interview, routine-prompt, preflight) and the INTENT template asset; they are authored in parallel because they are independent files that only cross-*reference* each other (SKILL.md links the three references and the INTENT template). Per the "parallel siblings + verification gate" pattern, the `consistency/` subdir runs one level deeper to check those cross-references actually resolve and the verbs/terms agree — it is where the prompt↔CLI verb-drift hazard is killed against the live `wkas --help`.

## Reference Documents
- [R01 Approved plan §Track B structure + §The action spine](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the exact file layout, the A0–A10 STRIPS spine, the [PI-OWNED] flags, the best-practices constraints (<500-line SKILL.md, refs one level deep, forward-slash paths, no bundled .sh)
- [R02 KT usd-bio v1 §Artifacts A–G](/Users/hacker/Documents/explore/async_work_style/__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — verbatim source for the interview, cadence→cron map, INTENT skeleton, routine template, pre-flight checklist
- [R05 wkas CLI reference](/Users/hacker/Documents/explore/async_work_style/skills/working-async/scripts/wkas/docs/cli.md) — the exact, current verb surface every authored artifact must match
- [R08 wkas-patterns](/Users/hacker/Documents/explore/async_work_style/skills/working-async/references/wkas-patterns.md) — the LLM cookbook verbs the routine prompt must use
- [R04 working-async SKILL.md](/Users/hacker/Documents/explore/async_work_style/skills/working-async/SKILL.md) — the handoff target and the disambiguation reference for the description

## Goal
Author SKILL.md + the three references + the INTENT template as parallel artifacts, then gate their mutual consistency.

## Pre-conditions
- [ ] `test-definition.md` (B-0) is done — its test matrix scopes what each artifact must cover
- [ ] `wkas doctor` (A-2) is live so the authored preflight reference cites the real surface

## Success Gates
- ✅ `skills/working-async-setup/{SKILL.md, references/setup-interview.md, references/routine-prompt.md, references/preflight.md, assets/INTENT.template.md}` all exist [static]
- ✅ The five parallel leaves are done and the `consistency/` gate is done (links resolve, verbs match live `--help`) [static] [run]

## Status
```mermaid
graph TD
    skill-md[SKILL.md Orchestrator Spine]:::inprogress
    setup-interview[setup-interview Reference]:::inprogress
    routine-prompt[routine-prompt Reference]:::inprogress
    preflight[preflight Reference]:::inprogress
    intent-template[INTENT Template Asset]:::inprogress
    consistency[Cross-Reference Consistency Gate]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `skill-md.md` | 📄 Leaf Task | 🔄 In Progress |
| `setup-interview.md` | 📄 Leaf Task | 🔄 In Progress |
| `routine-prompt.md` | 📄 Leaf Task | 🔄 In Progress |
| `preflight.md` | 📄 Leaf Task | 🔄 In Progress |
| `intent-template.md` | 📄 Leaf Task | 🔄 In Progress |
| `consistency/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
