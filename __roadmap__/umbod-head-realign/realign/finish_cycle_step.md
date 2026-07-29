# Realign inside the merge-back

**Goal**: After a successful merge-back, `finish-cycle` checks out the PI working branch, warning and continuing when the checkout is blocked.
**Pre-conditions**:
- [ ] `git_ops::checkout_branch` available on the integration branch
**Success Gates**:
- ⬜ `cargo build && cargo clippy --all-targets` clean
- ⬜ The realignment is reached from both callers of the merge-back helper — the fresh path and the conflict-resume path — via a single insertion point
- ⬜ A blocked realignment produces a stderr warning and `Ok(())`, never an `Err`
- ⬜ No occurrence of `merge_back_to_main_or_refuse` remains in the crate
**References**: [R01 Hand-off Questions](../../../__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md) — the working theory this leaf implements, and why the guard is deliberately left alone

## Step 1: Realign HEAD on every successful merge-back arm
**Goal**: Discharge the caller responsibility `merge_no_ff` documents but never performs.
**Implementation Logic**:
In `skills/umbod/scripts/umbod/src/commands/llm/finish_cycle.rs`, the merge-back helper at line 730 already resolves the target branch once as `let branch = crate::git_ops::working_branch(repo);` (line 738) and matches on `merge_no_ff`'s outcome. Add the realignment at the end of its `Ok` arms, inside the helper rather than at its call sites. That single insertion point covers both callers — the fresh path at line 458 and `resume_merge_back_after_conflict` at line 697 — and the `Err(conflict)` arm returns early, so the refusal path is skipped by construction and needs no guard.

Realign on all three success arms (`FastForwarded`, `MergeCommitMade`, `NoOp`). `NoOp` matters: it means the PI branch already carries the cycle while HEAD is still on topic, which is the same misalignment.

Call `crate::git_ops::checkout_branch(repo, &branch)` and collapse every non-success into a warning: an inner `Ok(())` emits `umbod: finish-cycle: HEAD realigned to` the branch, while an inner `Err(CheckoutBlock)` or an outer `Err` emits one `umbod: warning:` line naming where HEAD was left, that the cycle is complete on the PI branch, the `git checkout` recovery, and the reason — then returns `Ok(())`.

The best-effort posture is a deliberate decision, not laziness, and the code comment must say why: at this point the close commit, the tag, and the merge commit have all landed, so a non-zero exit would report a finished cycle as failed and would make the exit code depend on unrelated worktree state. The realistic blockers are self-inflicted by finish-cycle itself — `update_roadmap_best_effort` (step 5, after the L3 gate) has `dirtree-rdm` rewrite roadmap files, and `stage_roadmap_ref_mutations` deliberately leaves foreign-prefix refs unstaged with only a warning (line 1243). finish-cycle already treats that exact case as warn-and-continue; this matches it.

Match the house advisory style exactly: lowercase, `umbod:`-prefixed, backticked identifiers, no glyph and no emoji — the output canon retires the check, cross, and warning glyphs outright and `tests/render_golden.rs` enforces it. `begin_cycle.rs:202-210` is the tonal model.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/llm/finish_cycle.rs` — realignment block plus its rationale comment inside the merge-back helper's success arms; the success advisory and the `warning:` advisory strings.
**Consistency Checks**: `cargo build && cargo clippy --all-targets && cargo test --test cmd_finish_cycle` (expected: PASS)
**Commit**: `fix(umbod-finish-cycle): re-align HEAD to the PI working branch after the merge-back`

## Step 2: Retire the main-specific naming in the merge-back helper
**Goal**: Stop the code from claiming a hardcoded branch that it stopped using when `umbod.pi.branch` shipped.
**Implementation Logic**:
The runtime strings are already correct — line 738 resolves `working_branch(repo)` and the conflict diagnostic at lines 782-787 interpolates the resolved branch. The naming and the prose are not. Rename `merge_back_to_main_or_refuse` to `merge_back_to_pi_branch_or_refuse` and update both call sites (lines 458 and 697). Then de-hardcode the doc comments that describe it: line 190, lines 242-244 (the re-run-safety comment), and lines 446-450 (the step-9 block comment) all name `main` where they mean the configured PI working branch.

Scope discipline: this step is a rename plus comment edits. No behaviour change, no signature change beyond the name.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/llm/finish_cycle.rs` — `merge_back_to_pi_branch_or_refuse` (renamed from `merge_back_to_main_or_refuse`, both call sites updated), branch-generic doc comments at the four sites listed above.
**Consistency Checks**: `! grep -rqn merge_back_to_main_or_refuse src/ && cargo build && cargo clippy --all-targets` (expected: PASS)
**Commit**: `refactor(umbod-finish-cycle): name the merge-back after the PI working branch`
