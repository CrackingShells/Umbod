# ack: the phantom-dirty index fix

**Goal**: Route `ack`'s commit step through `git_ops::commit_scoped`, deleting its inline overlay copy, so a clean repository stays clean after `umbod ack` — the reported bug.
**Pre-conditions**:
- [ ] `git_ops::commit_scoped` and `tests/common/` merged
- [ ] Bug reproduced on pristine `HEAD`: after `umbod ack`, `git status` reports `MM` on `STATUS.md`/`INBOX.md`/`QUESTIONS.md` whose worktree blob equals `HEAD`'s
**Success Gates**:
- ⬜ `git status --porcelain` empty immediately after `umbod ack` in a scripted sandbox, for all four PI files
- ⬜ `tests/e2e/05_phantom_dirty_gate.sh` turns GREEN
- ⬜ `cmd_ack_commits_pi_edits_when_changed` and `cmd_ack_multiple_runs_idempotent` carry cleanliness assertions and pass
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
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/pi/ack.rs` — `commit_pending_pi_edits` rewritten to call `crate::git_ops::commit_scoped`, inline overlay block and its `fs`/`PathBuf` imports removed as applicable, module doc corrected; `tests/cmd_ack.rs` — `mod common;`, cleanliness assertions added to `cmd_ack_commits_pi_edits_when_changed` and `cmd_ack_multiple_runs_idempotent`, local `init_repo_with_main_commit` deleted in favour of the shared one.
**Consistency Checks**: `cargo test --test cmd_ack && cargo test && bash tests/e2e/05_phantom_dirty_gate.sh target/release/umbod` (expected: PASS)
**Commit**: `fix(umbod-ack): refresh the on-disk index so ack leaves the repository clean`
