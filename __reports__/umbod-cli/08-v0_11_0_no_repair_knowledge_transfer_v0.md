# umbod v0.11.0 "no repair" campaign — Knowledge Transfer (v0)

Date: 2026-10-18

## Executive Summary
- What shipped / changed: `umbod repair` and `umbod validate --fix/--confirm` are deleted; `validate` is a pure detector; no fault, refusal or advisory text prescribes a fix. Finalized cycles are classified without tags (`cycles::cycle_seal`) and every destructive path refuses them. finish-cycle re-runs complete their own interrupted transaction under the cycle lock. begin-cycle gates on state and open hard questions. validate detects topic/folder mismatch and conflict markers and reports missing `refs/umbod` hash refs as advisories. Single-topic commands no longer parse their siblings and resolve topics by exact name. Prevention fixes: scoped PI state commits, atomic INBOX replacement under a sidecar lock, no clobbering checkout, cross-worktree refusal, never-reused cycle numbers.
- Primary outcomes: every damaging v0.10.0 outcome in round 07's repro corpus is inverted except the deliberately deferred aggregate views (round-07 notice). Suite 1424 → 1472 passed (about 60 repair/fix tests deleted, about 110 added), 0 failed; 66 commits since v0.10.0 (52 non-merge), 34 source files changed.

| Level | Leaves | Verifier findings | Routed back to the same implementer |
|---|---|---|---|
| 0 (coordinator) | scoped state commits | — | — |
| 1 | removal, seal, inbox, checkout | F1 BROKEN (carried to L2), F2 BROKEN, F4, F6 + messaging misses | 3 follow-up rounds |
| 2 | transaction, gates, detections, isolation | F1 regression BROKEN, F2, F3, F5 | 3 follow-up rounds |
| close | — | focused re-verification of the last fixes: none BROKEN; S1 (git `.lock` files left by a SIGKILL wedge the retry until removed), S2 (a user file named `.STATUS.md.tmp` collides with umbod's reserved temp name) recorded as known | — |

## Wins
- Adversarial verification paid for itself twice: the level-1 verifier found that finish-cycle still rewrote a finalized cycle (L1 F1), and the final verifier found a case-insensitive-FS regression introduced by the campaign itself (`begin-cycle ALPHA` corrupting commits and refs). Neither was in any spec.
- Routing verifier findings back to the warm implementer via SendMessage turned each fix into a 4–8 minute round instead of a cold 20-minute dispatch.
- Region ownership written into the README let four parallel leaves per level merge with one docs conflict in total.
- The round-07 repro corpus became the regression oracle for the close-out verifier.

## Pain Points
- **The scope came from the PI, not the agent.** The task started as a 60-minute bug ("repair reports a fix it never applies"); the PI reframed it as design rot and asked whether `repair` was worth keeping at all. Every subsequent finding followed from that reframing.
- **The first roadmap was oversized.** 11 leaves / 5 levels / 5 verifiers; the PI challenged it and two opposing structure reviews cut it to 8 / 2 / 2. The extra levels came from file overlap, not dependency.
- **A verifier polluted the integration branch.** A repro script I had copied into the repo sourced `./lib.sh` relative to the cwd; run from inside the repo it committed a junk file. Dropped with `git reset --keep`; corpus fixed (`b39c389`).
- **Spec defects shipped into briefs**: `strip_prefix` for repo-relative paths (would have misclassified on macOS `/var`; caught by the plan review), a `SLUG_PATTERN` gate that would have made `_errands` unaddressable (implementer refused it — correctly — but the replacement guard then missed case-insensitivity), drifted line numbers, a clippy baseline assumed to be 2 when it was 4, and `cargo test --test x a b` (invalid multi-filter syntax) in three Consistency Checks.
- The roadmap grammar cannot express `feat!` or the repo's `rdm`/`report` types, so breaking-change intent had to live in Gotchas.

## Root Causes
- The coordinator wrote leaf specs from explorer reports without executing every claim; line numbers and helper signatures were second-hand.
- "Validate against `SLUG_PATTERN`" was copied from a reviewer's suggestion without checking the topics that exist; the real invariant ("resolve to an actual directory entry, byte-exact") was never stated.
- Scripts preserved as evidence were treated as documents, not as executable code that would be run by agents with arbitrary cwd.

## Next-cycle Changes
- Instruction changes: every path-resolution spec states the invariant (exact directory entry, case- and normalization-sensitive) instead of a regex; Consistency Checks use one filter per `cargo test` or `-- a b`; measure clippy/test baselines before writing gates.
- Workflow changes: any script committed to the repo must cd into a declared work dir before doing anything, and source helpers by script path; verifier briefs say "cd into scratch first, check `git status` after every batch" (worked in the final rounds).
- Review process changes: keep one adversarial verifier per level plus a focused re-verification of the last fixes before merging to `main`; keep findings routed to the warm implementer.

## Artifacts to Preserve
- Round-07 findings, notice and repro corpus: `07-repair_retirement_and_state_damage_findings_v0.md`, `07-aggregate_invalid_rows_notice_v0.md`, `07-repro/`.
- Campaign roadmap with LEVEL-1 and LEVEL-2 OUTCOMES: `__roadmap__/umbod-v0-11-0-no-repair/`.
- `cycles::cycle_seal` / `allocate_cycle_number`, `topics::load_topic`, `git_ops::branch_checked_out_elsewhere`, `topics::lock_inbox` — the primitives later work should reuse.

## Open Questions
- v0.12.0: aggregate `invalid` rows for `status` / `questions` / `list` (round-07 notice).
- Is refusing finish-cycle in the "PI on main in the primary worktree, worker in a linked worktree" layout acceptable long-term, or should finish-cycle run its merge-back in the owning worktree?
- Should the begin-cycle gate fail closed on a malformed QUESTIONS.md (today fail-open, mirroring `next`)?
- A refused fresh begin may already have checked out and synced `topic/<slug>`; worth reading STATUS/QUESTIONS from the PI-branch tip blob to make the refusal mutation-free?
- A killed finish can still leave dirtree-rdm roadmap edits staged, which trips the L3 gate on retry.
- A SIGKILL at the wrong instant can leave a libgit2 `.lock` file (index, branch, tag or `refs/umbod` ref); the retry fails with E_INTERNAL naming that file until it is removed. umbod deliberately does not delete git locks.
