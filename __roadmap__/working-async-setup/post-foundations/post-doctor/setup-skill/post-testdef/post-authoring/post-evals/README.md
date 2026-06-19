# Post-Evals

## Context
Runs after evals (B-2) pass. Holds install/verify (B-3) and then description-opt (B-4). B-3 symlinks the skill and runs the end-to-end dry-run; B-4 (deeper) optimizes the description last, once behavior is settled.

## Reference Documents
- [R01 Approved plan §Development methodology steps 6–7 and §Verification (Track B)](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — symlink, end-to-end dry-run in a throwaway repo, description-last
- [R11 B-0 test-definition leaf](../../test-definition.md) — the dry-run scenarios

## Goal
Install and verify the evaluated skill end-to-end, then finalize its description.

## Pre-conditions
- [ ] `evals.md` (B-2) is done — the skill passes the A/B loop and elicits-not-invents

## Success Gates
- ✅ All children (`install-verify.md`, `post-install/`) are done [static]

## Status
```mermaid
graph TD
    install-verify[B-3 Symlink Install + E2E Verification]:::inprogress
    post-install[Post-Install]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `install-verify.md` | 📄 Leaf Task | 🔄 In Progress |
| `post-install/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
