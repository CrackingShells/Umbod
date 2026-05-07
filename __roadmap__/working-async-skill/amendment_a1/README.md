# Amendment A1: PI workflow drift remediation

## Context

Amendment A1 corrects a PI-UX drift discovered during the verification walkthrough's first step (`wkas init crp` in `tests/test_1/`): the implementation made the worktree-per-active-topic mechanism visible to the PI, requiring `cd .wkas/worktrees/<slug>/` to edit `INTENT.md`. The plan's "main is undisturbed" was about git history, not the filesystem tree; the implementation conflated the two. This amendment relocates the four PI files onto main at project root, drops `wkas`'s ownership of worktrees (runtime owns them), and enhances `wkas ack` to commit pending PI edits with a greppable `pi-ack(<slug>):` message.

## Reference Documents

- [R01 gap analysis](../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — problem, evidence, root cause, impact, proposed solution
- [R02 architecture](../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — design decision, decoupled-data-lifetime rationale, migration

## Goal

Land the four-leaf P1 layer (drop worktree API + wake manifest-only + ack PI commits + plan reconciliation) so the P2 init rewrite can build on a clean foundation.

## Pre-conditions

- [ ] All original campaign leaves merged (cli/*, skill_content/*, integration/precommit_hook, integration/existing_skill_xrefs)
- [ ] Gap analysis + architecture reports present in the reports store
- [ ] `milestone/working-async-skill` is the working branch; `task/amendment-a1` was used to draft the amendment subtree

## Success Gates

- ✅ All P1 leaves complete (`git_ops_drop_worktree_api`, `wake_returns_manifest_only`, `ack_commits_pi_edits`, `plan_reconciliation`)
- ✅ P2 (`init_rewrite/`) inherits a workspace with no callers of the dropped worktree API
- ✅ Cargo build clean; full test suite green

## Status
```mermaid
graph TD
    git_ops_drop_worktree_api[Drop worktree management API from git_ops]:::amendment
    wake_returns_manifest_only[Wake returns manifest only, no working-tree switch]:::amendment
    ack_commits_pi_edits[Wkas ack commits pending PI file edits]:::amendment
    plan_reconciliation[Reconcile plan file with corrected interpretation]:::amendment
    init_rewrite[Phase 2: rewrite wkas init]:::amendment
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `git_ops_drop_worktree_api.md` | 📄 Leaf Task | 🔵 Amendment |
| `wake_returns_manifest_only.md` | 📄 Leaf Task | 🔵 Amendment |
| `ack_commits_pi_edits.md` | 📄 Leaf Task | 🔵 Amendment |
| `plan_reconciliation.md` | 📄 Leaf Task | 🔵 Amendment |
| `init_rewrite/` | 📁 Directory | 🔵 Amendment |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
