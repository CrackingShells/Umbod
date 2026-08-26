# umbod-v0-9-1-patch

## Context
Patch release umbod v0.9.0 → v0.9.1. Two reminders drove this: (1) `reopen`'s `--confirm` refusal
exits `E_INTERNAL`/15 instead of the documented `E_REFUSED`/7, and a stale canon path in a doc
comment; (2) `project --add`/`--reassign` silently accept non-existent paths while `--directory`/
`--project` fail only much later with a generic message. Session research found the reopen bug is
shared by all four lifecycle verbs (`close`/`pause`/`resume`/`reopen`) via `state_change.rs:63`, and
that the path-validation fix needs a new shared helper plus a fail-fast policy at both the project
registry and the global `--directory`/`--project` flags, deliberately excluding `init`/`doctor` to
avoid a chicken-and-egg break. Full narrative and decisions: plan file
`/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md`.

## Goal
Ship v0.9.1: correct `E_REFUSED` exit codes for all four PI lifecycle refusal paths, fix the stale canon-path comment, and make project-path validation fail fast with two distinguishable typed errors, doc-regenerated to match.

## Pre-conditions
- [ ] Plan approved (this campaign is Phase 0 of that approved plan)
- [ ] `cd skills/umbod/scripts/umbod && cargo build && cargo test` passes on the current tip before any leaf starts (this worktree's own crate copy, not the `~/.claude` symlink)

## Success Gates
- ✅ `umbod reopen`/`close`/`pause`/`resume`'s refusal paths all exit 7 (`E_REFUSED`), proven by an exit-code/error-kind assertion in `tests/cmd_state_transitions.rs`, not a string-contains
- ✅ `src/ux/render/human.rs:6` cites `wkas-output-ux`, matching the other five references in the crate
- ✅ `project --add`/`--reassign` reject a non-existent path (`E_NOTFOUND`) and a real directory lacking `__threads__/` (`E_ARGUMENT`) distinctly, proven by tests in `tests/cmd_project.rs`
- ✅ `--directory`/`--project` fail fast with the same two distinguishable codes for every command except `init`/`doctor`/`project`/`discover`, which still work against a fresh, uninitialized directory
- ✅ `cargo run --example regen_docs -- --check` passes with `docs/cli.md` reflecting all of the above, no stale "currently surfaces as E_INTERNAL" notes remaining
- ✅ `cargo test` (full suite) and `tests/e2e/*.sh` pass on the integration branch tip

## Status
```mermaid
graph TD
    misc_fixes[Independent Mechanical Fixes]:::done
    path_validation[Project Path Validation]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `misc_fixes/` | 📁 Directory | ✅ Done |
| `path_validation/` | 📁 Directory | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
