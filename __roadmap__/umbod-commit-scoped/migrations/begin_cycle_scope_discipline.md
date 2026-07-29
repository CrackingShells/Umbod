# begin-cycle: stop sweeping pre-staged content

**Goal**: Migrate `begin_cycle::commit_paths` off the live on-disk index onto `commit_scoped`, so a file the PI staged but never named to umbod stops being swept into a protocol commit.
**Pre-conditions**:
- [ ] `git_ops::commit_scoped` and `tests/common/` merged
- [x] Defect reproduced: with HEAD on `topic/t` and `draft.md` staged, `umbod begin-cycle t` produces `chore(t): consume pi-reviewed` whose tree CONTAINS `draft.md`
**Success Gates**:
- ⬜ `tests/e2e/04_scope_discipline.sh` turns GREEN
- ⬜ New `begin_cycle_ignores_unrelated_staged_changes` passes: `draft.md` absent from the commit tree AND still staged with an unchanged blob
- ⬜ `begin_cycle_commits_pi_reviewed_flip` (which already asserts cleanliness at `cmd_begin_cycle.rs:858`) still passes unchanged
- ⬜ Both existing `commit_paths` call sites — the pi-reviewed flip and the WORKLOG-template commit — still land their expected trees
- ⬜ `cargo test` ≥923 passed / 0 failed
**References**: [R01 Test Definition](../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risk R3, the intentional behaviour change and why no existing test can assert it

## Step 1: Rebuild `commit_paths` on `commit_scoped`
**Goal**: Give begin-cycle the same scope discipline the scratch-index callers already have, and cover the resulting behaviour change.
**Implementation Logic**:
`commit_paths` (`begin_cycle.rs:500`) loads `scoped.index()` — the LIVE on-disk index — `add_path`s its own paths, then `index.write_tree()`. `write_tree` serialises the ENTIRE index, so any unrelated staged entry rides into the commit's tree. Reproduced: a `draft.md` the PI staged and never mentioned ends up committed inside `chore(t): consume pi-reviewed`, silently.

The path is reachable only when HEAD is already on `topic/<slug>`, because `checkout_branch` returns early at `git_ops.rs:186` before reaching its dirty-tree gate at `:190`; when HEAD is on the PI branch the gate refuses first with `E_REFUSED`. HEAD already being on the topic branch is the normal steady-state worker flow, so this is not an edge case.

Replace the body with a `commit_scoped` call, keeping the function's signature and both call sites unchanged so the pi-reviewed flip and the WORKLOG-template commit are unaffected in message and content. The behaviour that changes — deliberately — is that unrelated staged content is no longer swept in; it stays staged and uncommitted, which is what the PI intended by not naming it.

Note for the implementer: `commit_scoped` returns `Option<Oid>` while `commit_paths` returns `Oid`. `commit_paths` is only ever called with a non-empty path list, so map `None` to an explicit internal error rather than silently returning a sentinel — a `None` here would mean a caller regression and should be loud.

Coverage must be added, not just inherited: today's live-index shape deliberately includes pre-staged content, so no existing test asserts its exclusion, and "compiles, old suite still green" is not evidence of the change working. Add `begin_cycle_ignores_unrelated_staged_changes` following the shape of `cmd_ack.rs:350` `cmd_ack_ignores_unrelated_staged_changes` verbatim — stage an unrelated file, run the command, assert absent from tree and still staged with an unchanged blob — with that four-step assertion pair factored into `tests/common/` so the two copies cannot drift.

Separately, and without migrating it: add a comment at `finish_cycle::commit_close_cycle` recording that its live-index shape is safe ONLY because the L3 gate (`assert_clean_working_tree`, `finish_cycle.rs:976`, `include_untracked(true)`, single exempt path) guarantees a clean tree before it runs — verified empirically, it refuses with `E_REFUSED: working tree has untraced files`. The migration there is deferred by PI decision: the leak is unreachable, and retyping `stage_roadmap_ref_mutations` risks losing its silent-skip tolerance for absent roadmap files, which would crash a cycle.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/llm/begin_cycle.rs` — `commit_paths` rebuilt on `crate::git_ops::commit_scoped`; `src/commands/llm/finish_cycle.rs` — explanatory comment at `commit_close_cycle` recording the L3-gate safety property and the deferral; `tests/common/` — shared `assert_unrelated_staged_file_untouched`; `tests/cmd_begin_cycle.rs` — new `begin_cycle_ignores_unrelated_staged_changes`.
**Consistency Checks**: `cargo test --test cmd_begin_cycle && cargo test && bash tests/e2e/04_scope_discipline.sh target/release/umbod` (expected: PASS)
**Commit**: `fix(umbod-begin-cycle): stop sweeping unrelated staged content into protocol commits`
