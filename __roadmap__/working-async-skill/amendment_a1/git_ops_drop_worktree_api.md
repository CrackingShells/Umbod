# Drop worktree management API from git_ops

**Goal**: Remove `worktree_path`, `create_worktree`, `remove_worktree`, and `ensure_gitignore_entry` from `git_ops`'s public API; keep `create_topic_branch`, snapshot ref ops, cycle tag ops, and the pre-commit hook installer.
**Pre-conditions**:
- [ ] Branch `task/a1-git-ops-drop-worktree` from `milestone/working-async-skill`
- [ ] Gap analysis report exists at `__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md`
- [ ] Cargo workspace builds clean on `milestone/working-async-skill`
**Success Gates**:
- ⬜ `git_ops::create_worktree` / `remove_worktree` / `ensure_gitignore_entry` / `worktree_path` are no longer pub
- ⬜ `cargo build --release` no warnings; `cargo clippy --release --all-targets -- -D warnings` clean
- ⬜ `tests/git_worktree.rs` is reduced to the 3 branch-creation tests; the 5 worktree-create/remove tests are removed
- ⬜ No remaining references in `src/` to the dropped symbols
**References**: [R01 gap analysis](../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root cause + impact, [R02 architecture](../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — decoupling rationale

---

## Step 1: Remove the four worktree-mgmt functions and their tests

**Goal**: One-pass deletion of the dead code path.

**Implementation Logic**:
1. In `src/git_ops.rs`: delete `pub fn worktree_path`, `pub fn create_worktree`, `pub fn remove_worktree`, `pub fn ensure_gitignore_entry` and any private helpers used only by them. Keep `pub fn create_topic_branch` and all snapshot ref / cycle tag / hook installer functions.
2. In `tests/git_worktree.rs`: delete `git_worktree_path_is_under_dot_wkas_worktrees`, `git_worktree_ensure_gitignore_entry_is_idempotent`, `git_worktree_ensure_gitignore_entry_appends_to_existing`, `git_worktree_create_and_remove_worktree`, `git_worktree_remove_missing_is_noop`, `git_worktree_create_worktree_refuses_when_path_exists`. Keep the 3 branch-creation tests. Rename file to `git_branches.rs` if test count is now branch-only; otherwise leave as-is and update the file-level doc comment.
3. Remove the now-unused imports from `tests/git_worktree.rs` (or `git_branches.rs`).
4. Inspect any callers of the dropped symbols — Step 2 ("rewrite init") will fix the only known caller (`commands/pi/init.rs`); the cleanup here only needs to keep the workspace compilable. If `cargo check` fails because of init's calls, mark them with `// TODO(A1)` and let the init-rewrite leaf land the real fix.

**Deliverables**: `src/git_ops.rs` (with the four pub functions removed), `tests/git_worktree.rs` or `tests/git_branches.rs` (reduced to branch-creation tests), no leftover imports of the dropped symbols.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo build --release 2>&1 | tail -1 | grep -q Finished` (expected: PASS)
**Commit**: `refactor(working-async): drop worktree-management API from git_ops`
