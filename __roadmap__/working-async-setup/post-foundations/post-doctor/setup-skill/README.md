# Track B — working-async-setup Skill

## Context
Track B — the `working-async-setup` skill itself. Depends only on A-2 (`wkas doctor`), so it runs in parallel with the doctor tests (A-4). It begins with a test-definition report (B-0) that rigorously derives the representative scenarios, then everything downstream: authoring the skill, evals, install/verify, and description optimization. The whole subgraph is governed by the PI-ownership guardrail — the skill elicits the PI's topic/INTENT/INBOX/cadence, never invents them.

## Reference Documents
- [R01 Approved plan §Track B](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the action spine A0–A10, the skill folder structure, best-practices constraints, the development methodology
- [R02 KT report usd-bio v1](../../../../__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — artifacts A–G (interview, cadence→cron, INTENT skeleton, routine template, pre-flight checklist) and the elicit-vs-execute principle
- [R04 working-async SKILL.md](../../../../skills/working-async/SKILL.md) — the cycle-runner this skill hands off to; the description must disambiguate from it
- [R09 writing-reports and managing-roadmaps skills](/Users/hacker/.claude/skills/managing-roadmaps/SKILL.md) — writing-reports (test-definition type) used by B-0; managing-roadmaps drives execution

## Goal
Build the `working-async-setup` skill end-to-end: derive its test matrix (B-0), author it (B-1), evaluate (B-2), install and verify (B-3), and optimize its description last (B-4).

## Pre-conditions
- [ ] `doctor.md` (A-2) is done — `wkas doctor` exists and conforms to the UX canon (the skill's A0 preflight reads it)

## Success Gates
- ✅ `skills/working-async-setup/` is authored, evaluated, symlinked, and a dry-run elicits (never invents) topic/INTENT/INBOX/cadence [run] [behavioral]
- ✅ All children (`test-definition.md`, `post-testdef/`) are done [static]

## Status
```mermaid
graph TD
    test-definition[B-0 Test-Definition Report]:::inprogress
    post-testdef[Post-Test-Definition]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `test-definition.md` | 📄 Leaf Task | 🔄 In Progress |
| `post-testdef/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
