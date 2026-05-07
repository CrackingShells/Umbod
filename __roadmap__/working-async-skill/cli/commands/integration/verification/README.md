# End-to-end verification

## Context

Final gate: a real-but-low-stakes topic exercises the full asymmetric-async loop end-to-end. Runs after pre-commit hook + cross-skill integration are in place. Lives at depth 4 from the campaign root, so by BFS guarantee everything else completed first — including the parallel `skill_content/` chain.

## Reference Documents

- [R01 design plan §Verification walkthrough](../../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Twelve-step CRP-structure-function walkthrough (project init → topic creation → cold-start → PI steering → roadmap promotion → hard-block → unblock → multi-topic → escalation → resolution → close → git replay).

## Goal

Run the full design-plan walkthrough on a real topic and confirm every step behaves as specified.

## Pre-conditions

- [ ] All CLI commands implemented and individually tested
- [ ] Pre-commit hook installs cleanly
- [ ] Cross-skill integration (dirtree-rdm + committing-changes) wired

## Success Gates

- ✅ All twelve verification steps from the design plan pass
- ✅ Cycle dirs are byte-for-byte unchanged after later cycles execute (immutability)
- ✅ `git checkout cycle/<topic>/<NNN>` reproduces any cycle exactly
- ✅ State machine transitions match the plan's FSM (active → needs-pi-review → blocked → active → … → closed)

## Status
```mermaid
graph TD
    walkthrough[End-to-end walkthrough on a low-stakes topic]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `walkthrough.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
