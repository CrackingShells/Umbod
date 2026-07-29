# ack: the phantom-dirty index fix

**Goal**: Route `ack`'s commit step through `git_ops::commit_scoped`, deleting its inline overlay copy, so a clean repository stays clean after `umbod ack` — the reported bug.
**Pre-conditions**:
- [ ] `git_ops::commit_scoped` and `tests/common/` merged
- [ ] Bug reproduced on pristine `HEAD`: after `umbod ack`, `git status` reports `MM` on `STATUS.md`/`INBOX.md`/`QUESTIONS.md` whose worktree blob equals `HEAD`'s
**Success Gates**:
- ⬜ `git status --porcelain` empty immediately after `umbod ack` in a scripted sandbox, for all four PI files
- ⬜ `tests/e2e/05_phantom_dirty_gate.sh` turns GREEN and is un-`#[ignore]`d in `tests/e2e_scenarios.rs`
- ⬜ The `git add -A` lines are REMOVED from `tests/e2e/01`, `02`, `03` and those scenarios still pass — otherwise they stay blind to a reintroduction of this defect
- ⬜ `cmd_ack_commits_pi_edits_when_changed` and `cmd_ack_multiple_runs_idempotent` carry cleanliness assertions and pass
- ⬜ NEW regression test: after `ack` then `priority`, the acked content is STILL in `HEAD` (content-reversion guard, see below)
- ⬜ `cmd_ack_ignores_unrelated_staged_changes` still passes unchanged — scope discipline preserved
- ⬜ `ack.rs` contains no `IndexEntry {` construction
- ⬜ `cargo test` ≥923 passed / 0 failed
**References**: [R01 Test Definition](../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risk R1, and why "a commit landed" assertions cannot catch this

## Step 1: Migrate `commit_pending_pi_edits` onto `commit_scoped`
**Goal**: Delete the third copy of the overlay logic and inherit the index refresh from the shared primitive.
**Implementation Logic**:
`commit_pending_pi_edits` currently probes each of the four PI files with `repo.status_file`, builds a `pending: Vec<(&'static str, PathBuf)>` of those that differ, then hand-rolls the scratch-index overlay inline (no named helper, unlike its two siblings) and commits — never refreshing the on-disk index. That omission is the bug.

Keep everything that decides *what* to commit: the `status_is_pending` predicate, the `pending` construction, and `build_ack_summary`'s stem list (`ack` is the only caller needing stem labels like `INTENT`, and it keeps that `(stem, rel)` pairing locally — which is why `commit_scoped` takes a plain `&[PathBuf]`). Delete only the tree-building block: the `head_tree` seed, the scratch `Index::new()`, and the `fs::read` + `repo.blob` + `IndexEntry` loop.

Map `commit_scoped`'s `Ok(None)` onto the existing `CommitOutcome::NoChanges` and `Ok(Some(oid))` onto `CommitOutcome::Committed { sha, files }`, so the printed summary and the `--json` envelope are byte-identical to today for both outcomes. `ack` short-circuits to `NoChanges` before calling when `pending` is empty, so the `None` branch is belt-and-braces.

Also correct the module doc: lines 25-28 currently claim the commit step "stages only the four PI files via `index.add_path`, never `add_all`", which was never true of this function — it used `repo.blob` + `IndexEntry` into a scratch index. Replace with an accurate description and a short subsection naming the index-consistency guarantee and why it matters (a phantom-dirty index trips `checkout_branch`'s gate and blocks the next cycle on a change that does not exist, and the gate's "commit or stash" advice cannot discharge it).

Then strengthen the two existing tests rather than adding new ones: `cmd_ack.rs:280` `cmd_ack_commits_pi_edits_when_changed` gains `assert_repo_clean_tracked` (tracked-only — this fixture plants no `.gitignore`, and `reset_stall_counter` writes an untracked `.umbod/`), and `cmd_ack.rs:401` `cmd_ack_multiple_runs_idempotent` asserts cleanliness after EACH of its three runs, not just the last, so a fix that only refreshes on the final call is caught.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/pi/ack.rs` — `commit_pending_pi_edits` rewritten to call `crate::git_ops::commit_scoped`, inline overlay block and now-unused imports removed, module doc corrected; `tests/cmd_ack.rs` — `mod common;` plus cleanliness assertions on `cmd_ack_commits_pi_edits_when_changed` and `cmd_ack_multiple_runs_idempotent`.
**Consistency Checks**: `cargo test --test cmd_ack` (expected: PASS)
**Commit**: `fix(umbod-ack): refresh the on-disk index so ack leaves the repository clean`

## Step 2: Guard against the content-reversion consequence
**Goal**: Pin the most severe consequence of the stale index, which no cleanliness assertion expresses directly.
**Implementation Logic**:
The stale index is not merely cosmetic. Verified empirically on pristine `HEAD`: `umbod init t` → `umbod ask t "<question>"` → `umbod ack t` correctly commits the question to `HEAD`; then `umbod priority t high`, run WITHOUT discharging the phantom dirt, produces a `HEAD` in which **the question is gone**. `git show HEAD:__threads__/t/QUESTIONS.md` no longer contains it.

The mechanism: `priority` (and every `state_change` command) stages only `STATUS.md` into the LIVE on-disk index and then calls `index.write_tree()`, which serialises the WHOLE index — including the stale pre-ack blobs for the files `ack` committed but never refreshed. So a command that touches only `STATUS.md` silently reverts `QUESTIONS.md` and `INBOX.md` in the committed history. The working tree keeps the good content, so there is no on-disk data loss, but the history is wrong and `git status` then reports the file as modified again — inviting the PI to "fix" it by re-committing, which masks that a revert ever happened.

This is why the PI's manual `git add -A` habit was load-bearing rather than cosmetic: it was the only thing standing between them and silently reverted acknowledgements.

The fix for it is entirely `ack`'s — given a clean incoming index, `priority` and the `state_change` family are correct, which is why they are not migrated. But the property deserves a direct test, because a cleanliness assertion after `ack` does not *state* it: add a test that acks real QUESTIONS content, runs `priority`, and asserts the content is still present in `HEAD`. That test fails against pristine `HEAD` and must be shown doing so.
**Deliverables**: `skills/umbod/scripts/umbod/tests/cmd_ack.rs` — new `ack_then_priority_preserves_acked_content`; `tests/e2e/01_pi_lifecycle.sh`, `tests/e2e/02_full_cycle.sh`, `tests/e2e/03_multi_cycle.sh` — the `git add -A` workaround lines removed so those scenarios also guard the invariant; `tests/e2e_scenarios.rs` — `e2e_05_phantom_dirty_gate` un-`#[ignore]`d.
**Consistency Checks**: `cargo test --test cmd_ack --test e2e_scenarios` (expected: PASS)
**Commit**: `test(umbod-ack): guard against a stale index silently reverting acked content`
**Consistency Checks**: `cargo test --test cmd_ack && cargo test && bash tests/e2e/05_phantom_dirty_gate.sh target/release/umbod` (expected: PASS)
**Commit**: `fix(umbod-ack): refresh the on-disk index so ack leaves the repository clean`
