# cycle-003-redesigns

## Context
Cycle 3 of the V0 walkthrough on `tests/test_3` (topic `crp`) closed `result/success` but surfaced an algorithmic conflict between the L3 honesty-contract gate (which requires mid-cycle commits) and the pre-commit hook (which rejects every commit while an open `cycle-NNN/` directory lacks its closing tag). The agent escaped with `git commit --no-verify`, opened Q-001, and continued. This campaign fixes the underlying disagreements, re-architects the cross-branch synchronization, and rewrites the verifier-mandate that was found to under-scope its audits across all four cycles. Lands before cycle 4 of `tests/test_3`.

## Reference Documents
- [R01 Cycle-003 stream analysis](../../tests/test_3/__reports__/working_async_skill_e2e/cycle-003.analysis.md) — observed frictions and tool-call timeline
- [R02 honesty-contract](../../skills/working-async/references/honesty-contract.md) — L3 gate worker-mandate dispatch pattern that the verifier-mandate must mirror
- [R03 verifier-mandate](../../skills/working-async/references/verifier-mandate.md) — current mandate, to be rewritten
- [R04 cycle-protocol](../../skills/working-async/references/cycle-protocol.md) — current dispatch directive, to be replaced
- [R05 wkas-patterns](../../skills/working-async/references/wkas-patterns.md) — finish-cycle L3 gate framing
- [R06 validate.rs source](../../skills/working-async/scripts/wkas/src/validate.rs) — check_orphan_cycles and other validate primitives
- [R07 git-discipline](../../skills/working-async/references/git-discipline.md) — branch/worktree/tag conventions to be extended with cycle-merge semantics

## Goal
Eliminate the L3-gate-vs-pre-commit-hook deadlock, wire `begin-cycle`/`finish-cycle` as a symmetric `main ⇄ topic/*` sync pair, and rewrite the verifier-mandate so cycle verification is non-idempotent and inspects the actual cycle output. Only the depth-0 sibling pair (`verifier_mandate_rewrite.md` and `wkas_redesign/`) is parallelizable — the rewrite touches `references/*.md` only, with no source-tree overlap. All `wkas` source-tree work is serialized inside `wkas_redesign/` as a sequential chain (each leaf owns a disjoint slice of `src/`, `tests/`, and `docs/`), so BFS execution cannot race on `validate.rs`, `git_ops.rs`, `precommit_e2e.rs`, `cli.md`, or `error.rs`.

## Pre-conditions
- [ ] Cycle-003 analysis exists at `tests/test_3/__reports__/working_async_skill_e2e/cycle-003.analysis.md`
- [ ] `wkas` builds cleanly on `main` (`cargo build --release` from `skills/working-async/scripts/wkas/`)
- [ ] The four sub-agent audit reports from this design discussion have been read and their findings folded into each leaf task's Implementation Logic

## Success Gates
- ✅ Cycle 4 fires on `tests/test_3/crp` and closes without any `--no-verify` git invocation in the stream
- ✅ Cycle 4's `finish-cycle` produces a `--no-ff` merge commit on `main` carrying the closed cycle's history
- ✅ Cycle 4's verifier sub-agent runs at least one bash call enumerating the cycle's touched files (`git diff --stat` or `wkas diff`) and the verdict block carries the structured-evidence lanes
- ✅ `cargo test --release` passes across `wkas` (no regression in pre-commit, finish-cycle, or roadmap-integration suites)
- ✅ No `colgrep -e "no-verify"` matches under `__threads__/` or `__reports__/` in the cycle-4 stream

## Status
```mermaid
graph TD
    wkas_redesign[wkas redesign chain]:::planned
    verifier_mandate_rewrite[Verifier-mandate rewrite]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `wkas_redesign/` | 📁 Directory | ⬜ Planned |
| `verifier_mandate_rewrite.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
