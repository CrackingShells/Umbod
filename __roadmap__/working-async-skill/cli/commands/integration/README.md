# Pre-commit hook and cross-skill integration

## Context

Two parallel leaves at this level: the pre-commit hook installer (load-bearing enforcement against LLM bypassing `wkas`) and the cross-skill integration glue (calling `dirtree-rdm` for roadmap status updates, deferring to `committing-changes` for commit messages). Both depend on a working command surface from the parent. A `verification/` subdir at depth +1 holds the end-to-end walkthrough that exercises everything.

## Reference Documents

- [R01 design plan §wkas init / §Cross-skill integration](../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Spec for the hook behavior and cross-skill call points.

## Goal

Wire the pre-commit hook installer into `wkas init` and add cross-skill integration code paths that call `dirtree-rdm` (when a topic has a roadmap) and produce commit messages compatible with `committing-changes` discipline.

## Pre-conditions

- [ ] All six command-group leaves complete and tested
- [ ] `validate` command works (the hook calls it)

## Success Gates

- ✅ `wkas init` installs `.git/hooks/pre-commit` (idempotent — does not duplicate)
- ✅ Hook runs `wkas validate` on every commit; commits with malformed STATUS frontmatter or hand-written cycle dirs are blocked with clear errors
- ✅ When topic has a roadmap, `wkas finish-cycle` invokes `dirtree-rdm` to update node status
- ✅ Commits produced by `wkas finish-cycle` follow `committing-changes` discipline (Conventional Commits, scope = topic slug)
- ✅ End-to-end walkthrough (under `verification/`) passes

## Status
```mermaid
graph TD
    precommit_hook[Pre-commit hook installer]:::planned
    existing_skill_xrefs[Cross-skill integration with dirtree-rdm and committing-changes]:::planned
    verification[End-to-end verification]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `precommit_hook.md` | 📄 Leaf Task | ⬜ Planned |
| `existing_skill_xrefs.md` | 📄 Leaf Task | ⬜ Planned |
| `verification/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
