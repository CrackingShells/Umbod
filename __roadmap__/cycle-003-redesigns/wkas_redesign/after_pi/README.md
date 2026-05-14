# Hook redesign gate

## Context
Depth-2 gate that runs only after `pi_branch_alignment` is done. The single leaf here owns all three hook-redesign concerns (orphan-cycle removal, tagged-cycle immutability at staging time, INTENT.md write protection) as a 5-step task with one commit per step, so `validate.rs`, `ux/error.rs`, and `precommit_e2e.rs` only ever see one author.

## Goal
Land the hook surgery cleanly before the merge architecture work begins.

## Pre-conditions
- [ ] `pi_branch_alignment` is `done` — `git_ops::assert_head_on_main` exists, no outstanding edits to `git_ops.rs`
- [ ] `cargo test --release` is green

## Success Gates
- ✅ `hook_redesign.md` complete with all five step gates green
- ✅ `cargo test --release` passes after the leaf
- ✅ A real mid-cycle `git commit` on `topic/<slug>` is admitted by the installed hook

## Status
```mermaid
graph TD
    hook_redesign[Hook redesign (orphan removal, immutability staging, INTENT protection)]:::inprogress
    after_hook[Cycle merge architecture gate]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `hook_redesign.md` | 📄 Leaf Task | 🔄 In Progress |
| `after_hook/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
