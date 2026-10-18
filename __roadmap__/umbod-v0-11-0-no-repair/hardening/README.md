# Hardening

## Context
Level 2 of the v0.11.0 campaign. Runs after all four level-1 leaves are merged: it consumes `cycles::cycle_seal` (cycle_seal_guards), the shrunken `ViolationCode` match sites (remove_repair_and_fix), and the safe `merge_no_ff`/worktree preflight (git_checkout_safety). Produces the finish-cycle transaction semantics, the begin-cycle gates, the new pure detections, and per-topic isolation.

## Goal
Make the cycle commands fail-closed and idempotent, add the missing detections, and stop one broken topic from bricking the others.

## Pre-conditions
- [x] All four level-1 leaves merged `--no-ff` into the integration branch; verifier findings F2, F4, F6 fixed and merged, F1 carried into finish_cycle_transaction (see campaign README LEVEL-1 OUTCOMES)
- [x] `cycles::cycle_seal` and `CycleSeal` exist on the integration tip (`git grep -n "pub fn cycle_seal" -- skills/umbod/scripts/umbod/src/cycles.rs`)

## Success Gates
- ✅ `cargo test --no-fail-fast` 0 `test result: FAILED` after the LAST level-2 merge (the gate/fixture seam only shows up combined)
- ✅ The level-2 verifier (also the integrated close-out) reruns R02 against the release binary and reports every damaging v0.10.0 outcome inverted
- ✅ `cargo run --example regen_docs -- --check` passes after the last merge

## Gotchas
**REGION OWNERSHIP.** finish_cycle_transaction: `finish_cycle.rs:194-477` (except git_checkout_safety's preflight lines), `:681-715`, the L3 gate text `:1019-1029`, `:227`, `:799`, `state.rs` stall-counter fns, `references/git-discipline.md:185-228`, `references/cycle-protocol.md:205-225`, docs/cli.md finish-cycle section. begin_cycle_gates: `begin_cycle.rs:270-345` and the gate insertion before `create_cycle_dir`, `tests/cmd_begin_cycle.rs:240`, every fixture the gate breaks, `references/cycle-protocol.md:105-125`, `references/folder-spec.md` §4-5 gate wording, docs/cli.md begin-cycle gate prose (`:1451-1453,1498`). validate_detections: `validate.rs` check fns + `ViolationCode` + `ValidationReport` + `validate_topic`, `pi/validate.rs` view, `tests/validate_aggregator.rs` counts, docs/cli.md validate code list and regenerated "(N checks)" lines, `references/folder-spec.md:347`. per_topic_isolation: new fns in `topics.rs`, the one topic-resolution line in each single-slug command (`begin_cycle.rs:145-146`, `finish_cycle.rs:206-207`, `abort_cycle.rs:63`, `ask.rs:144`, `diff.rs:151`, `inbox_ack.rs:183`, `answer.rs:150`, `pi/inbox.rs:84`, `pi/show.rs:437`, `shared/log.rs:232`), `next.rs` exclusion. One-line conflicts on those resolution lines are expected; the coordinator resolves them at rebase.
**FIXTURE CHAINING RULE.** begin_cycle_gates makes `begin-cycle` refuse from `needs-pi-review`, which every `per-cycle` finish leaves. Any level-2 test that runs a second `begin-cycle` after a finish must either use `review_cadence: on-milestones` or `ack` between cycles (precedent: `tests/worklog_inplace.rs:296-301`). begin_cycle_gates owns updating every pre-existing fixture its gate breaks.
**LEVEL-2 OUTCOMES (recorded at level close, 2026-10-18).**
(1) All four leaves merged after rebase onto the moving tip, no textual conflicts; full suite 1462 passed after the last merge, all e2e green. Accepted deviations: per_topic_isolation dropped the SLUG_PATTERN gate (it would make `_errands` unaddressable and change `../x` from exit 4 to 8) for a one-component/non-hidden/non-symlink guard; begin_cycle_gates gates before `--abort-prior` discards and rewrote folder-spec §6; finish_cycle_transaction takes the cycle lock before reclaim/L3, merges back by close-commit OID, and stages the stall counter in `.umbod/counter.pending`.
(2) FINAL VERIFIER (also integrated close-out): F1 of level 1 HELD (triple byte/mode-identical, uncommitted STATUS edit survives, tag created); no messaging DEFECT in any fault/refusal/advisory text; no R01 outcome newly broken; every damaging R01 outcome inverted except the deliberately deferred aggregates.
(3) VERIFIER F1, BROKEN REGRESSION (coordinator reproduced): on macOS's case-insensitive FS `load_topic` accepted `ALPHA` for `alpha`, so `begin-cycle ALPHA` committed `chore(ALPHA)` paths and created `refs/umbod/snapshots/ALPHA/000` (v0.10.0: exit 4). Routed to the isolation implementer, together with the pre-existing same bug in ack/pause/resume/close/reopen/priority.
(4) VERIFIER F2: a deleted sealed cycle dir let begin-cycle reuse the tagged number and finish-cycle then died with E_INTERNAL; allocation routed to the seal implementer, the fact-only refusal to the transaction implementer.
(5) VERIFIER F3/F5: a stale `.umbod/counter.pending` could undo an `ack` reset; a SIGKILL could leave `.STATUS.md.tmp` or staged HANDOFF/ARTIFACTS index entries that wedge retries. Routed to the transaction implementer.
(6) ACCEPTED, documented: a refused fresh begin may already have checked out and synced `topic/<slug>` (gate runs after the sync); malformed QUESTIONS.md is fail-open for the gate (mirrors `next`, flagged by validate); `next` shows broken topics only under `--explain`; without `refs/umbod` hash refs tampering with a sealed file is not detected (advisory only).
(7) RELEASE RUNBOOK: `git cliff --bumped-version` must run from the crate dir (or with `--config skills/umbod/scripts/umbod/cliff.toml`); from the repo root it uses the default config and reports v1.0.0.
(8) CLOSE: the three follow-up merges (`7272074`, `e758b9f`, `62951aa`) were re-attacked by a focused re-verifier: no BROKEN; S1 git `.lock` files after SIGKILL and S2 a user file named `.STATUS.md.tmp` recorded as known (round-08 report). Final: 1472 passed, all e2e green.
**LEVEL-2 VERIFIER ATTACKS.** Tag-failure re-run completes with outcome/state/`tagged` read from HANDOFF/STATUS/tag (not args) and the stall counter incremented exactly once; phantom re-run exits 0 "already finalized"; `--resume` of an Open cycle is not refused by the gate even with an open hard question or an uncommitted `needs-pi-review` STATUS; gate refusal leaves no cycle dir, no snapshot ref, no STATUS change; conflict-marker false positives in fenced code blocks and setext `=======` underlines; a clone without `refs/umbod/*` gets an advisory, not a hook block; `topic` ≠ folder detected; a broken sibling STATUS does not affect any single-slug command; `next` lists the broken topic as excluded; exit codes 2/3/4/7 and JSON shapes unchanged where not intended; full R02 rerun; scrub audit.

## Status
```mermaid
graph TD
    finish_cycle_transaction[Finish Cycle Transaction]:::done
    begin_cycle_gates[Begin Cycle Gates]:::done
    validate_detections[Validate Detections]:::done
    per_topic_isolation[Per Topic Isolation]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `finish_cycle_transaction.md` | 📄 Leaf Task | ✅ Done |
| `begin_cycle_gates.md` | 📄 Leaf Task | ✅ Done |
| `validate_detections.md` | 📄 Leaf Task | ✅ Done |
| `per_topic_isolation.md` | 📄 Leaf Task | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
