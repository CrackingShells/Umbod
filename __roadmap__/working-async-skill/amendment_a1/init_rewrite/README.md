# Phase 2: rewrite wkas init

## Context

Phase 2 of amendment A1: rewrite `commands::pi::run_init` to scaffold + commit the four PI files on main (no worktree side effect, no `.wkas/worktrees/` directory). Depends on the P1 leaf `git_ops_drop_worktree_api` (which removes the API the old init relied on).

## Reference Documents

- [R01 gap analysis](../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root cause + impact + proposed solution for the worktree-leakage drift
- [R02 architecture](../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design and migration strategy

## Goal

`wkas init <slug>` deposits `__threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md` on main at project root, commits them on main with `feat(<slug>): scaffold topic`, and creates `topic/<slug>` from main HEAD.

## Pre-conditions

- [ ] All P1 leaves done; `cargo build` clean on `milestone/working-async-skill`
- [ ] `git_ops` no longer exposes `create_worktree` / `remove_worktree` / `ensure_gitignore_entry`

## Success Gates

- ✅ `init_commits_on_main` leaf complete; tests assert on-main scaffolding
- ✅ Propagation phase (`propagation/`) inherits a working main-anchored init

## Status
```mermaid
graph TD
    init_commits_on_main[Wkas init commits four PI files on main]:::amendment
    propagation[Phase 3: propagate to docs and tests]:::amendment
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `init_commits_on_main.md` | 📄 Leaf Task | 🔵 Amendment |
| `propagation/` | 📁 Directory | 🔵 Amendment |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
