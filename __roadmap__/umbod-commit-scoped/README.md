# umbod-commit-scoped

## Context
`umbod ack` commits correctly but never refreshes the repository's on-disk git index, so `git status` reports `MM` on PI files byte-identical to the new `HEAD` (index != HEAD, worktree != index, worktree == HEAD). The PI has been running `git add -A` by hand after every ack for weeks; the refusal's "commit or stash" advice cannot discharge it because there is genuinely nothing to commit. The root cause is not a missing line — the "seed a scratch index from HEAD, overlay paths, commit, refresh the index" pattern is copy-pasted three times byte-for-byte (`init.rs:360`, `inbox_ack.rs:707`, and inline in `ack.rs`) and one copy drifted. This campaign gives that discipline a single home in `git_ops`, migrates the callers onto it, and closes a second reproduced defect where `begin-cycle` sweeps unrelated pre-staged content into protocol commits. Consumes nothing external; produces v0.7.2.

## Reference Documents
- [R01 Test Definition](../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — the 6-risk list and 15-row test matrix this campaign's coverage derives from

## Goal
One `git_ops::commit_scoped` primitive owns both scope discipline and on-disk index consistency; every protocol-commit caller routes through it; a clean repository stays clean after every `umbod` command.

## Pre-conditions
- [x] Plan approved (`~/.claude/plans/you-are-going-very-jazzy-moon.md`)
- [x] Baseline recorded: `cargo test` = 923 passed / 0 failed across 53 binaries
- [x] Primary bug reproduced on pristine `HEAD` by the three-hash method (index vs `HEAD` vs worktree blob)
- [x] `begin-cycle` scope leak reproduced; `finish-cycle`'s proven unreachable behind the L3 gate
- [x] Uncommitted candidate fix in `ack.rs` discarded, tree clean

## Success Gates
- ⬜ `git status --porcelain` empty after every command of a scripted `init → ask → inbox → ack → begin-cycle → finish-cycle` session
- ⬜ A second `begin-cycle` immediately after an `ack` is not refused by a phantom-dirty gate
- ⬜ `begin-cycle` leaves an unrelated pre-staged file out of its commit tree AND still staged in the index
- ⬜ The three duplicated overlay implementations are gone; exactly one remains, in `git_ops`
- ⬜ Every new assertion is proven to fail against the unfixed code, with the failure output recorded
- ⬜ `cargo build && cargo clippy --all-targets && cargo test` clean; ≥923 passed / 0 failed
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` → `v0.7.2`

## Status
```mermaid
graph TD
    commit_scoped_helper[Scoped-commit primitive in git_ops]:::inprogress
    tests_common_foundation[Shared test fixtures and cleanliness assertion]:::planned
    migrations[Call-site migrations]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `commit_scoped_helper.md` | 📄 Leaf Task | 🔄 In Progress |
| `tests_common_foundation.md` | 📄 Leaf Task | ⬜ Planned |
| `migrations/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
