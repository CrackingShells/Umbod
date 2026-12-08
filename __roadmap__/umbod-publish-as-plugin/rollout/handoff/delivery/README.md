# Delivery

## Context
Verifies the documented tree, then puts it in front of the gates once. Consumes everything `handoff` and `rollout` produced and produces a merged campaign on `main` plus a verified first release.

## Goal
The campaign merges only after every machine-checkable gate passed and one independent reader failed to break it.

## Pre-conditions
- [ ] `policy_docs` merged into the milestone branch, working tree clean
- [ ] The active `gh` account can push and open pull requests in `CrackingShells/Umbod`

## Success Gates
- ✅ `tools/plugin_install_check.sh` exits 0 and leaves nothing behind
- ✅ Every campaign gate passes on the integrated HEAD
- ✅ The independent verifier's findings each carry a reproduction, and confirmed ones are fixed
- ✅ The pull request is green on its merged head

## Status
```mermaid
graph TD
    local_verification[Local Verification]:::done
    after[After]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `local_verification.md` | 📄 Leaf Task | ✅ Done |
| `after/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
