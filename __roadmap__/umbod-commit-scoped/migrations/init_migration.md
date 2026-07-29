# init: de-duplicate onto commit_scoped

**Goal**: Delete `init`'s private copy of the overlay-and-refresh logic and route `commit_scaffold_on_main` through `commit_scoped`, with zero observable behaviour change.
**Pre-conditions**:
- [ ] `git_ops::commit_scoped` and `tests/common/` merged
**Success Gates**:
- ⬜ `stage_workdir_path` and the manual post-commit refresh loop are both deleted from `init.rs`
- ⬜ `cargo test --test cmd_init` green with NO assertion changed except the added cleanliness one
- ⬜ `cmd_init_happy_path_writes_templates_and_commits_on_main` additionally asserts `assert_repo_clean_untracked`
- ⬜ `.gitignore` is still committed only when `ensure_gitignore_entries` actually modified it (`cmd_init_gitignore_idempotent` proves the re-run case)
- ⬜ `cargo test` ≥923 passed / 0 failed
**References**: [R01 Test Definition](../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risks R2 and R4 (refactor changes what gets committed, not just how)

## Step 1: Route `commit_scaffold_on_main` through `commit_scoped`
**Goal**: One fewer copy of the pattern, provably identical output.
**Implementation Logic**:
`init` is already correct — it carries the post-commit refresh (`init.rs:491-508`) that `ack` lacks. This is therefore a pure de-duplication whose success criterion is that nothing changes: same commit message, same tree, same on-disk index state.

Delete `stage_workdir_path` (`init.rs:360`) and the manual refresh loop, and build the path list for `commit_scoped` instead. The conditional `.gitignore` overlay stays in the caller: `commit_scoped` knows nothing about `.gitignore` semantics, so `commit_scaffold_on_main` decides whether to append that path based on its existing `include_gitignore` flag. This is the easiest place in the campaign to slip — appending `.gitignore` unconditionally would stage a no-op path on every sibling-topic `init` — so verify against `cmd_init_gitignore_idempotent` (`tests/cmd_init.rs:272`) and `cmd_init_gitignore_preserves_user_rules` (`:303`) specifically.

Preserve the empty-repo branch: `commit_scaffold_on_main` tolerates no `HEAD` (defensive, for a project with no commits), and `commit_scoped` must be handed that case unchanged rather than the caller pre-checking.

Then strengthen the richest existing test rather than adding one: `cmd_init.rs:86` `cmd_init_happy_path_writes_templates_and_commits_on_main` already asserts template files, STATUS defaults, tree contents, hook installation, and the gitignore sentinel. Add `assert_repo_clean_untracked` — the stricter form is valid here because this test's own subject is that `init` plants the `.umbod/` ignore rule, so "no stray files at all" is a meaningful and stronger claim than tracked-only.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/pi/init.rs` — `commit_scaffold_on_main` rewritten to build a `Vec<PathBuf>` and call `crate::git_ops::commit_scoped`, `stage_workdir_path` deleted, manual refresh loop deleted; `tests/cmd_init.rs` — `mod common;`, `assert_repo_clean_untracked` added to the happy-path test, local `init_repo_with_main_commit` replaced by the shared one.
**Consistency Checks**: `cargo test --test cmd_init && cargo test` (expected: PASS)
**Commit**: `refactor(umbod-init): route the scaffold commit through the shared scoped-commit primitive`
