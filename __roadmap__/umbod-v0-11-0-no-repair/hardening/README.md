# Hardening

## Context
Level 2 of the v0.11.0 campaign. Runs after all four level-1 leaves are merged: it consumes `cycles::cycle_seal` (cycle_seal_guards), the shrunken `ViolationCode` match sites (remove_repair_and_fix), and the safe `merge_no_ff`/worktree preflight (git_checkout_safety). Produces the finish-cycle transaction semantics, the begin-cycle gates, the new pure detections, and per-topic isolation.

## Goal
Make the cycle commands fail-closed and idempotent, add the missing detections, and stop one broken topic from bricking the others.

## Pre-conditions
- [x] All four level-1 leaves merged `--no-ff` into the integration branch; verifier findings F2, F4, F6 fixed and merged, F1 carried into finish_cycle_transaction (see campaign README LEVEL-1 OUTCOMES)
- [x] `cycles::cycle_seal` and `CycleSeal` exist on the integration tip (`git grep -n "pub fn cycle_seal" -- skills/umbod/scripts/umbod/src/cycles.rs`)

## Success Gates
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED` after the LAST level-2 merge (the gate/fixture seam only shows up combined)
- ⬜ The level-2 verifier (also the integrated close-out) reruns R02 against the release binary and reports every damaging v0.10.0 outcome inverted
- ⬜ `cargo run --example regen_docs -- --check` passes after the last merge

## Gotchas
**REGION OWNERSHIP.** finish_cycle_transaction: `finish_cycle.rs:194-477` (except git_checkout_safety's preflight lines), `:681-715`, the L3 gate text `:1019-1029`, `:227`, `:799`, `state.rs` stall-counter fns, `references/git-discipline.md:185-228`, `references/cycle-protocol.md:205-225`, docs/cli.md finish-cycle section. begin_cycle_gates: `begin_cycle.rs:270-345` and the gate insertion before `create_cycle_dir`, `tests/cmd_begin_cycle.rs:240`, every fixture the gate breaks, `references/cycle-protocol.md:105-125`, `references/folder-spec.md` §4-5 gate wording, docs/cli.md begin-cycle gate prose (`:1451-1453,1498`). validate_detections: `validate.rs` check fns + `ViolationCode` + `ValidationReport` + `validate_topic`, `pi/validate.rs` view, `tests/validate_aggregator.rs` counts, docs/cli.md validate code list and regenerated "(N checks)" lines, `references/folder-spec.md:347`. per_topic_isolation: new fns in `topics.rs`, the one topic-resolution line in each single-slug command (`begin_cycle.rs:145-146`, `finish_cycle.rs:206-207`, `abort_cycle.rs:63`, `ask.rs:144`, `diff.rs:151`, `inbox_ack.rs:183`, `answer.rs:150`, `pi/inbox.rs:84`, `pi/show.rs:437`, `shared/log.rs:232`), `next.rs` exclusion. One-line conflicts on those resolution lines are expected; the coordinator resolves them at rebase.
**FIXTURE CHAINING RULE.** begin_cycle_gates makes `begin-cycle` refuse from `needs-pi-review`, which every `per-cycle` finish leaves. Any level-2 test that runs a second `begin-cycle` after a finish must either use `review_cadence: on-milestones` or `ack` between cycles (precedent: `tests/worklog_inplace.rs:296-301`). begin_cycle_gates owns updating every pre-existing fixture its gate breaks.
**LEVEL-2 VERIFIER ATTACKS.** Tag-failure re-run completes with outcome/state/`tagged` read from HANDOFF/STATUS/tag (not args) and the stall counter incremented exactly once; phantom re-run exits 0 "already finalized"; `--resume` of an Open cycle is not refused by the gate even with an open hard question or an uncommitted `needs-pi-review` STATUS; gate refusal leaves no cycle dir, no snapshot ref, no STATUS change; conflict-marker false positives in fenced code blocks and setext `=======` underlines; a clone without `refs/umbod/*` gets an advisory, not a hook block; `topic` ≠ folder detected; a broken sibling STATUS does not affect any single-slug command; `next` lists the broken topic as excluded; exit codes 2/3/4/7 and JSON shapes unchanged where not intended; full R02 rerun; scrub audit.

## Status
```mermaid
graph TD
    finish_cycle_transaction[Finish Cycle Transaction]:::inprogress
    begin_cycle_gates[Begin Cycle Gates]:::inprogress
    validate_detections[Validate Detections]:::inprogress
    per_topic_isolation[Per Topic Isolation]:::inprogress
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `finish_cycle_transaction.md` | 📄 Leaf Task | 🔄 In Progress |
| `begin_cycle_gates.md` | 📄 Leaf Task | 🔄 In Progress |
| `validate_detections.md` | 📄 Leaf Task | 🔄 In Progress |
| `per_topic_isolation.md` | 📄 Leaf Task | 🔄 In Progress |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
