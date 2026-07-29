# Docs and reference alignment

**Goal**: Remove every passage that now states the opposite of the shipped behaviour, and describe the realignment where a reader would look for it.
**Pre-conditions**:
- [ ] `finish_cycle_step` merged: the realignment is the actual behaviour
**Success Gates**:
- ⬜ No file under `skills/umbod/` still asserts that `finish-cycle` leaves the checkout on the topic branch
- ⬜ `docs/cli.md` describes the realignment in finish-cycle's Behavior section and states what happens to HEAD on the conflict path
- ⬜ `references/git-discipline.md` no longer shows a manual `git checkout` as the cycle-boundary's closing step
- ⬜ Docs-only leaf: `git diff --stat` touches no `.rs` file
**References**: [R01 Location Map](../../../../__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md) — the doc surfaces that mention the guard and the merge automation

## Step 1: Update the CLI reference
**Goal**: Make `docs/cli.md` describe what the command now does, at the three places a reader checks.
**Implementation Logic**:
`skills/umbod/scripts/umbod/docs/cli.md` documents the merge-back at lines 1022-1027 without any mention of HEAD. Add the realignment sentence there, worded after the mirror-image passage that already exists for `begin-cycle`'s auto-checkout at lines 938-945 — same register, same level of detail, including that a blocked checkout warns rather than fails.

Two neighbouring passages also need a pass: the "Re-run semantic" block at lines 1033-1043, which should state that the conflict path leaves HEAD on `topic/<slug>` (unchanged behaviour, now worth saying explicitly since the success path no longer does), and the exit-code-0 wording at lines 1062-1065.

While in the file, sanity-check the PI-working-branch section at lines 27-43: its gated-command list stays correct and the guard is unchanged, but line 41-42's cycle-boundary-merge summary is the natural place for a one-clause mention that finish-cycle also hands the checkout back.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — realignment prose in finish-cycle's Behavior (lines 1022-1027), HEAD's fate on the conflict path (lines 1033-1043), exit-0 wording (lines 1062-1065), cycle-boundary summary (lines 41-42).
**Consistency Checks**: `grep -q 'realign' docs/cli.md` (expected: PASS)
**Commit**: `docs(umbod-cli): document the finish-cycle HEAD realignment`

## Step 2: Correct the skill reference docs
**Goal**: Retire the two reference passages that now assert the opposite, and the manual step they prescribe.
**Implementation Logic**:
`skills/umbod/references/cycle-protocol.md:212-215` currently states outright that "`finish-cycle` does not change the current checkout: it leaves HEAD on `topic/<slug>` as `begin-cycle` placed it." That is now false. Rewrite the paragraph to say finish-cycle hands the checkout back to the PI working branch after the merge-back, and keep the surrounding sentence about `umbod close` ending the branch's life intact.

`skills/umbod/references/git-discipline.md` needs two edits. §2's responsibility table (lines 80-88) assigns checkout ownership solely to `begin-cycle`; finish-cycle now owns the return leg, so the table must show both. §4b's sequence diagram ends at line 230 with `PI->>PI: git checkout main; cycle visible as merge` — that manual step is exactly what this campaign removed, so the diagram should show the CLI performing it. Lines 35 and 72 also contain `checkout main` inside diagrams; check each in context and only change the ones that describe the cycle boundary rather than the PI's own independent workflow.

Prose only. Do not renumber sections or restructure the tables beyond the cells that change.
**Deliverables**: `skills/umbod/references/cycle-protocol.md` — rewritten §7 checkout paragraph; `skills/umbod/references/git-discipline.md` — §2 responsibility table showing finish-cycle's return-leg ownership, §4b sequence diagram with the CLI-performed realignment.
**Consistency Checks**: `cd "$(git rev-parse --show-toplevel)" && ! grep -rq 'does not change the current checkout' skills/umbod/` (expected: PASS)
**Commit**: `docs(umbod-cycle-protocol): finish-cycle hands the checkout back to the PI branch`
