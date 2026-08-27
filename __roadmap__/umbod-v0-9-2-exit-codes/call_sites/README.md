# Call Sites

## Context
Depth-1 level of the v0.9.2 campaign. Runs after all four level-0 seams have landed and merged, and
consumes every one of them: `From<StatusError>`/`From<TopicsError>`/`From<ValidateError>` from
`src/ux/error.rs`, `find_topic` from `src/commands/shared/mod.rs`, `open_repo_on_working_branch` and
`commit_single_file_change` from `src/git_ops.rs`, and the `expect_*` assertions from `tests/common/`.
Every leaf here owns a disjoint set of source files so the siblings can run in parallel without merge
conflicts. Produces the corrected exit codes that `docs_and_verification/` then documents and proves
at the process boundary.

## Reference Documents
- [R01 untyped-error inventory](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — per-site file:line and target variant for every leaf here
- [R02 shared find_topic notice](../../../__reports__/umbod-cli/04-shared_find_topic_helper_notice_v0.md) — which 8 sites adopt the shared lookup, and why `repair.rs` does not

## Goal
Convert every enumerated untyped error site to its documented `UmbodError` variant, adopting the level-0 seams rather than hand-rolling each fix.

## Pre-conditions
- [ ] All four level-0 leaves `done` and merged into `claude/v0-9-2-bug-fixes-696d33`
- [ ] Level-0 integration checkpoint passed: `find_topic`'s and `From<StatusError>`'s not-found wording agree
- [ ] Each leaf's task worktree created from the integration branch tip, NOT from `main`

## Success Gates
- ⬜ Every site in R01's inventory is either converted, or recorded in that leaf's Progress notes as legitimately `Internal`
- ⬜ All 9 branch-guard sites adopt `open_repo_on_working_branch`, with `pi/ack.rs` still on its deliberate opportunistic path
- ⬜ Both duplicate commit helpers are collapsed onto `commit_single_file_change`
- ⬜ All 8 topic-lookup sites call the shared `find_topic`; zero private copies remain
- ⬜ `cargo test --no-fail-fast` green after each leaf's merge, conflicts included

## Gotchas
**DISPATCHED IN THREE WAVES, THOUGH THE GRAPH IS STILL PARALLEL.** These seven leaves are siblings and have no dependency on each other; the waves are purely a coordinator scheduling decision (rate-limit management, and reviewing the slug mandate's first application before six leaves copy it). Do not read the waves as roadmap structure. Wave A: `pi_lifecycle_errors`, `begin_and_abort_cycle_errors`. Wave B: `finish_cycle_errors`, `shared_read_errors`, `diff_and_snapshot_errors`. Wave C: `pi_read_errors`, `topic_match_ambiguous_unification`.
**ONE GENUINE CROSS-LEAF FILE OVERLAP, resolved by wave order.** `pi_lifecycle_errors` and `diff_and_snapshot_errors` BOTH touch `src/git_ops.rs` — the former only inside the `#[cfg(test)] mod tests` block (the two test gaps inherited from level 0), the latter only in the snapshot-ref functions near lines 528 and 670. They are in different waves precisely so the second rebases over the first rather than conflicting. Each must confine its edits to its own region of that file; if you find yourself editing the other's region, stop and report it.
**WAVE A ESTABLISHES THE SLUG PATTERN.** `state_change.rs` is the single site in the whole campaign where the exhaustive `From<StatusError>` genuinely regresses a message (it builds the slug inside the `UmbodError` body, which a generic `From` cannot reproduce). Wave A's handling of it is reviewed before waves B and C apply the same mandate, so get it right and describe what you did precisely in your report.
**WAVE A'S RENDERED MESSAGE, for waves B and C to match.** `begin_cycle.rs`'s slug site renders as ``failed to parse STATUS.md for topic `alpha`: topic not found: no STATUS.md at `<path>` `` — slug appears exactly once, no stutter, so the interleave pattern works. One wart worth knowing rather than churning over: the surviving context says "failed to parse" while the root cause is now "not found", which is mildly inaccurate for a missing file. The same pairing will appear at `priority.rs`, `ack.rs` and both `finish_cycle.rs` sites, since all four carry similar "failed to read/parse STATUS" context. Do NOT rewrite that context just for tidiness — the message is informative and names the slug, and churning it would make the five sites diverge from each other. Only reword if you are touching the line anyway.
**FILE OWNERSHIP IS EXCLUSIVE.** Each leaf owns the files listed in its own Deliverables and must not edit a sibling's files, even to fix an obvious adjacent bug — report it instead. The partition is by file precisely because `llm/begin_cycle.rs` alone holds a Refused, a NotFound, a `parse_status` and an InvalidArgument site; partitioning by error category would put three leaves in one file.
**THE BRANCH-GUARD ADOPTION IS DISTRIBUTED.** The 9 guard sites live across `pi_lifecycle_errors` (pause/resume/close/reopen/init/priority), `pi_read_errors` (repair), `shared_read_errors` (inbox) and `topic_match_ambiguous_unification` (answer). No single leaf can confirm all 9 adopted it — that is a coordinator integration check, not a leaf gate.
**`pi/ack.rs:138` MUST KEEP ITS `if let Ok(repo)` FORM.** Its opening is deliberately opportunistic because synthetic-topic tests use a non-git tempdir; the doc comment says so. Unifying it with the strict 9 would break `cmd_ack` tests and silently disable the gate's error path.
**TWO BORDERLINE SITES ARE ALREADY SETTLED — do not re-litigate.** `llm/diff.rs:171` and `llm/finish_cycle.rs:232` are both `NotFound`, because `docs/cli.md` documents `diff` as "topic not found, or cycle range names a snapshot that does not exist" and `finish-cycle` as "topic / cycle not found".

## Status
```mermaid
graph TD
    begin_and_abort_cycle_errors[Begin And Abort Cycle Errors]:::done
    finish_cycle_errors[Finish Cycle Errors]:::done
    diff_and_snapshot_errors[Diff And Snapshot Errors]:::done
    pi_lifecycle_errors[PI Lifecycle Errors]:::done
    pi_read_errors[PI Read Errors]:::done
    shared_read_errors[Shared Read Errors]:::done
    topic_match_ambiguous_unification[Topic Match Ambiguous Unification]:::done
    docs_and_verification[Docs And Verification]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `begin_and_abort_cycle_errors.md` | 📄 Leaf Task | ✅ Done |
| `finish_cycle_errors.md` | 📄 Leaf Task | ✅ Done |
| `diff_and_snapshot_errors.md` | 📄 Leaf Task | ✅ Done |
| `pi_lifecycle_errors.md` | 📄 Leaf Task | ✅ Done |
| `pi_read_errors.md` | 📄 Leaf Task | ✅ Done |
| `shared_read_errors.md` | 📄 Leaf Task | ✅ Done |
| `topic_match_ambiguous_unification.md` | 📄 Leaf Task | ✅ Done |
| `docs_and_verification/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `pi_lifecycle_errors.md` | --- | 4 | wave A, branch claude/v092-pi-lifecycle. 6 of 9 strict guard sites adopted; ack tolerant. Both level-0 test gaps closed. Found ack.rs's FSM refusal is a 2nd unreachable site. git_ops edits confined to mod tests. |
| `begin_and_abort_cycle_errors.md` | --- | 4 | wave A, branch claude/v092-begin-abort. Found begin_cycle's FSM refusal unreachable, and an out-of-inventory write_status site (fixed, not test-driven). |
| `finish_cycle_errors.md` | --- | 3 | wave B. Real deterministic flock test written rather than taking the offered unit-test out. Found the coordinator's slug premise false for both its sites (they named the path, not the slug) — coordinator reworded. Both parse_status sites appear unreachable: enumerate_topics parses the same path first. |
| `shared_read_errors.md` | --- | 3 | wave B. Answered R01's open question: the umbod questions bug is an oversight, not divergence. Fixed BOTH parse_questions sites (leaf text said 'the other two'; there are 2 total). Guard adoption now 7/9. |
| `diff_and_snapshot_errors.md` | --- | 3 | wave B. Added GitOpsError::RefNotFound, promoted only on ErrorCode::NotFound — verified against git2 0.18.3 source, not assumed. No exhaustive match over GitOpsError exists, so zero arms forced. All six git suites pass individually. |
| `pi_read_errors.md` | --- | 3 | wave C. Closed the silent umbod status E_IO bug with a self-verifying chmod fixture that skips rather than false-passing. Applied the ValidateError non-transparent finding unprompted. Reported the show.rs QuestionsError gap instead of fixing it; coordinator handled it. |
| `topic_match_ambiguous_unification.md` | --- | 3 | wave C, adversarially verified. Contract change is exactly exit 8->7 for ask -t ambiguous; message text proven BYTE-IDENTICAL, so no wording drift. Guard adoption completed at 9/9. Verifier corrected two premises in the coordinator's brief. |
