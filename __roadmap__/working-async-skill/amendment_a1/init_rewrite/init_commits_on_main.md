# Wkas init commits four PI files on main

**Goal**: Rewrite `commands::pi::run_init` so it scaffolds `__threads__/<topic>/{STATUS,INTENT,INBOX,QUESTIONS}.md` on the **main** branch at the project root, commits the initial state on main, then creates `topic/<slug>` from that commit. No worktree creation, no `.wkas/worktrees/` directory, no `gitignore` mutation.
**Pre-conditions**:
- [ ] Branch `task/a1-init-commits-on-main` from `milestone/working-async-skill`
- [ ] Sibling P1 leaf `git_ops_drop_worktree_api` is done (the dropped APIs are no longer callable)
- [ ] Sibling P1 leaf `wake_returns_manifest_only` is done (consistent narrative around runtime-owned worktrees)
**Success Gates**:
- ⬜ `wkas init <slug>` commits the four PI files on main (verifiable: `git ls-tree main -- __threads__/<slug>/` shows all four blobs)
- ⬜ `wkas init <slug>` creates `topic/<slug>` branch from main HEAD; `git rev-parse main` and `git rev-parse topic/<slug>` are equal at init time
- ⬜ `wkas init <slug>` does NOT create any directory under `<project>/.wkas/worktrees/`
- ⬜ `wkas init <slug>` does NOT modify `.gitignore`
- ⬜ `wkas init <slug>` installs the pre-commit hook on first project use (idempotent across topics)
- ⬜ Initial commit message format: `feat(<slug>): scaffold topic` (unchanged from pre-A1)
- ⬜ Initial commit lands on **main** (verifiable: the commit is reachable from `main`)
- ⬜ `cargo build --release` clean; `cargo clippy -- -D warnings` clean
**References**: [R01 gap analysis](../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root cause + reproduction, [R02 architecture](../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design + migration

---

## Step 1: Rewrite `run_init` to scaffold + commit on main

**Goal**: One-pass implementation: directory + files + commit + branch + hook, all anchored on the project's main checkout.

**Implementation Logic**:
1. In `src/commands/pi/init.rs`:
   - Replace the worktree-based scaffolding flow. New flow: (a) validate slug, (b) refuse on dirty main, (c) create `<project_root>/__threads__/<slug>/` and write the four template files there with valid frontmatter, (d) install pre-commit hook (idempotent), (e) build a libgit2 commit on main with `feat(<slug>): scaffold topic` (using `commits::format_message(CommitType::Feat, slug, "scaffold topic")`), (f) create `topic/<slug>` branch pointing at the new commit (use `git_ops::create_topic_branch(repo, slug)` after the commit), (g) emit success summary including the project-root path of the four files (e.g., `__threads__/<slug>/INTENT.md`).
   - Remove all calls to `git_ops::create_worktree`, `git_ops::ensure_gitignore_entry`, and any `.wkas/worktrees/` path computation. Remove the import.
   - Update the module-level doc comment: now describes scaffold-on-main + branch-from-HEAD; mentions that the runtime is responsible for worktree creation when firing the cycle agent later.
   - Success summary text: `✓ initialized topic <slug>: branch topic/<slug>, INTENT.md at __threads__/<slug>/INTENT.md`. The PI's next action is "open INTENT.md and write the brief"; the message should make that obvious.
2. The pre-commit-hook install order: install BEFORE the commit. The hook bypass via libgit2 is already in place; hook installation itself is independent.
3. `--json` output: `{ "ok": true, "command": "init", "topic": "<slug>", "branch": "topic/<slug>", "main_commit": "<sha>", "intent_path": "__threads__/<slug>/INTENT.md", "hook_status": "installed|already_present|conflict_requires_force" }`.
4. Slug validation, dirty-main refusal, and existing-branch refusal stay unchanged.

**Deliverables**: `src/commands/pi/init.rs::run_init` (rewritten), `src/commands/pi/init.rs` module doc updated. Imports cleaned. Success summary revised.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo build --release 2>&1 | tail -1 | grep -q Finished` (expected: PASS)
**Commit**: `feat(working-async): wkas init scaffolds and commits on main, no worktree`

---

## Step 2: Update cmd_init tests to assert main-anchored scaffolding

**Goal**: Lock in the success-gate behaviors with regression tests.

**Implementation Logic**:
1. In `tests/cmd_init.rs`, rewrite or replace the prior assertions:
   - Assert the four PI files exist at `<project_root>/__threads__/<slug>/`.
   - Assert each file is committed on main (via `Repository::head() == main` and `git ls-tree main -- __threads__/<slug>/` returning all four blobs).
   - Assert `topic/<slug>` branch exists and points at the same commit as `main`.
   - Assert NO directory under `<project_root>/.wkas/worktrees/` exists.
   - Assert `.gitignore` is NOT modified (or only modified by the hook installer if that touches gitignore — verify the actual contract).
   - Assert pre-commit hook is installed at `.git/hooks/pre-commit` with `# wkas-managed` marker.
   - Existing slug-validation refusal tests (collision, dirty tree, invalid slug) stay; only the worktree-side assertions are replaced.
2. Add: `cmd_init_no_worktree_dir_created`: explicit assertion that `<project_root>/.wkas/worktrees/` does not exist after init.

**Deliverables**: `tests/cmd_init.rs` (updated assertions; new no-worktree-dir test).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release cmd_init 2>&1 | tail -3` (expected: PASS)
**Commit**: `test(working-async): assert wkas init scaffolds on main, creates no worktree`
