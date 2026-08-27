# Git Ops Shared Helpers

**Goal**: Add the two `git_ops` helpers that collapse a 9-way duplicated branch guard and a ~45-line duplicated commit routine.
**Pre-conditions**:
- [ ] Baseline `cargo test --no-fail-fast` green on the branch point
- [ ] `tests/cmd_pi_branch_alignment.rs` currently passes, so the guard's behaviour is pinned before it moves
**Success Gates**:
- ⬜ `cargo test --test cmd_pi_branch_alignment` passes unchanged
- ⬜ `cargo test --test cmd_state_transitions --test cmd_priority` passes unchanged
- ⬜ `cargo test --no-fail-fast` green with both helpers added and zero call sites edited
- ⬜ Neither helper changes the "failed to open git repo at" or commit-message wording
**References**: [R01 §Evidence](../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the exit-code contract these helpers must not disturb

## Step 1: Add `open_repo_on_working_branch`
**Goal**: Package the repo-open-plus-branch-guard preamble that nine handlers each re-derive.
**Implementation Logic**:
Nine PI-mutating handlers open the same two-line preamble: `Repository::open(root)` with the
byte-identical context string `"failed to open git repo at \`{}\`"`, immediately followed by
`assert_head_on_working_branch(&repo)?`. Add
`pub(crate) fn open_repo_on_working_branch(root: &Path) -> Result<Repository>` to `src/git_ops.rs`
performing exactly that sequence, with the same context wording.
The seam already half-exists: `assert_head_on_working_branch`'s own doc comment (`src/git_ops.rs:282`)
names this caller family — `ack`, `inbox`, `pause`, `resume`, `reopen`, `close`, `priority`, `repair` —
so the module already conceptually owns the guard; it was simply never packaged.
CRITICAL: `src/commands/pi/ack.rs:138` is a TENTH site that must NOT use this helper. Its open is
deliberately opportunistic (`if let Ok(repo) = Repository::open(project_root)`) because synthetic-topic
tests use a non-git tempdir, so a failure there means "no repo, no gate to enforce" rather than an
error. Its own comment says so. Provide a second, separate entry point for that shape — e.g.
`pub(crate) fn try_assert_working_branch(root: &Path)` — rather than unifying the two behaviours.
Silently making `ack` strict would break `cmd_ack` and disable a gate's error path.
ADDITIVE ONLY — do not convert any of the nine call sites here; depth-1 leaves own those files.
**Deliverables**: `src/git_ops.rs` — `pub(crate) fn open_repo_on_working_branch` and `pub(crate) fn try_assert_working_branch`, with doc comments naming the ack.rs exception
**Consistency Checks**: `cargo test --test cmd_pi_branch_alignment` (expected: PASS)
**Commit**: `refactor(git-ops): add open_repo_on_working_branch guard wrapper`

## Step 2: Add `commit_single_file_change`
**Goal**: Single-source the staging-and-commit routine duplicated between two PI commands.
**Implementation Logic**:
`commit_state_change` (`src/commands/pi/state_change.rs:93-138`) and `commit_priority_change`
(`src/commands/pi/priority.rs:155-203`) are line-for-line identical apart from two parameter names,
a one-line summary computation, and the trailing `.context(...)` string. Extract the shared body as
`pub(crate) fn commit_single_file_change(worktree_root: &Path, slug: &str, file_path: &Path, commit_type: CommitType, summary: &str, author: Option<&AuthorOverride>) -> Result<()>`
in `src/git_ops.rs`: strip_prefix the path, add to index, write tree, resolve the PI signature via
`crate::identity::pi_signature`, collect the optional parent commit, format the message via
`format_message`, and commit to HEAD.
Take the caller's context string as a parameter or let the caller add its own `.context(...)`, so
`state_change` and `priority` keep their distinct diagnostics. Do not collapse the two messages into
one generic string; that would lose which command failed.
Consider whether the staging portion should accept a closure so `finish_cycle.rs`'s
`commit_close_cycle` could become a third caller later. Its multi-file, roadmap-ref staging is
explicitly OUT OF SCOPE for this campaign — but a closure-shaped signature makes that a near-zero-cost
follow-up instead of a rewrite. Use judgement; if a closure complicates the two real callers, prefer
the simple signature and report the trade-off.
ADDITIVE ONLY — leave both original functions in place and unused-by-nothing; depth-1's
`pi_lifecycle_errors` leaf rewires them.
**Deliverables**: `src/git_ops.rs` — `pub(crate) fn commit_single_file_change`
**Consistency Checks**: `cargo build --tests` (expected: PASS)
**Commit**: `refactor(git-ops): add commit_single_file_change helper`

## Step 3: Unit-test both helpers and confirm no regression
**Goal**: Cover the new helpers directly and prove the additions are inert.
**Implementation Logic**:
`src/git_ops.rs` already has a `#[cfg(test)] mod tests` at line 1389 — extend it rather than adding a
second module. Test `open_repo_on_working_branch` on-branch (Ok) and off-branch (refused), and
`try_assert_working_branch` against a non-git tempdir (must not error). Test
`commit_single_file_change` writes one commit whose message matches `format_message`'s output and
whose tree contains the staged path.
A test that only asserts "does not panic" is tautological here — assert the observable: HEAD moved,
the message text, and the refusal's error type for the off-branch case.
Then run the full suite; it must match the 1284-passing baseline exactly.
**Deliverables**: `src/git_ops.rs` — new cases in the existing `mod tests`: `open_repo_on_working_branch_ok_on_pi_branch`, `open_repo_on_working_branch_refuses_off_branch`, `try_assert_working_branch_tolerates_non_git_dir`, `commit_single_file_change_writes_one_commit`
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `test(git-ops): cover the shared guard and commit helpers`
