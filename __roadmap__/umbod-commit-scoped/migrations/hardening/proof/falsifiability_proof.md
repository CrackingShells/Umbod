# Falsifiability proof

**Goal**: Execute — not describe — a revert/red/restore/green cycle for every fix in this campaign, recording the observed failure output.
**Pre-conditions**:
- [ ] Cleanliness sweep merged; `cargo test` green; all five e2e scenarios green
- [ ] Working tree clean, so each temporary revert is trivially restorable
**Success Gates**:
- ⬜ Every matrix row below has a recorded RED, quoting the actual diagnostic
- ⬜ Every revert restored; `cargo test` ≥923 passed / 0 failed afterwards
- ⬜ `git status --porcelain` clean at the end — no revert accidentally left applied
**References**: [R01 Test Definition](../../../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — the minimal must-run regression set

## Step 1: Break each fix, confirm red, restore, confirm green
**Goal**: Convert "these tests protect the fix" from a claim into an observation.
**Implementation Logic**:
This campaign exists because 923 tests failed to catch a bug that broke the PI's daily workflow for weeks. The corrective is not more tests but *demonstrably falsifiable* ones. Each row is executed by hand, in the working tree, and its failure output pasted into the report — a summary that merely asserts "verified" is not acceptable evidence.

Matrix:

| Revert | Must turn RED |
|:---|:---|
| Comment out `commit_scoped`'s post-commit index-refresh block | `git_ops` inline index-consistency test; `cmd_ack_commits_pi_edits_when_changed`; `cmd_ack_multiple_runs_idempotent`; `cmd_inbox_ack_commits_inbox_clear_and_archive`; `cmd_init_happy_path_...`; `tests/e2e/05_phantom_dirty_gate.sh` |
| Reseed `commit_scoped`'s scratch index from `repo.index()` instead of `HEAD`'s tree | `git_ops` scope-discipline test; `cmd_ack_ignores_unrelated_staged_changes`; `begin_cycle_ignores_unrelated_staged_changes`; `tests/e2e/04_scope_discipline.sh` |
| Restore `begin_cycle::commit_paths` to the live-index shape | `begin_cycle_ignores_unrelated_staged_changes`; `tests/e2e/04_scope_discipline.sh` |
| Hand-corrupt an index in the cleanliness self-test's "clean" case | the self-test's non-panicking assertion (proves the helper is not unconditionally panicking either) |

Two notes on interpretation. First, the single index-refresh revert should turn SIX things red across four commands — that fan-out is the payoff of consolidating into one primitive, and if fewer go red, a call site is not actually routed through `commit_scoped` and the migration is incomplete. Second, the e2e scenarios `04`/`05` were authored red before any fix landed and their entry-evidence output is already recorded, so this step re-confirms rather than establishes them.

Record everything in a findings report so the evidence survives the session: the command run, the assertion that failed, and the diagnostic it printed (the `HEAD`/index/worktree triple for cleanliness failures).
**Deliverables**: `__reports__/umbod_commit_scoped/01-findings_v0.md` — the executed matrix with observed RED output per row, the restored-green confirmation, and the final `cargo test` totals.
**Consistency Checks**: `cargo test && git status --porcelain` (expected: PASS)
**Commit**: `test(umbod-falsifiability): record the revert-and-confirm-red proof for the index fix`
