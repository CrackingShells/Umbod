# module_git_ops

**Goal**: Git operations specific to the protocol — worktree-per-active-topic, branch management, snapshot refs for `wkas diff`, lightweight cycle tags.
**Pre-conditions**:
- [ ] Branch `task/module-git-ops` from `milestone/working-async-skill`
- [ ] `cargo_scaffold` complete; `git2` dependency present
**Success Gates**:
- ✅ Worktree create/remove for `topic/<slug>` branches works without thrashing the main working tree
- ✅ Snapshot ref write/read at `refs/wkas/snapshots/<topic>/<NNN>` round-trips PI file content reliably
- ✅ Cycle boundary tag `cycle/<topic>/<NNN>` created at the right commit
- ✅ Pre-commit hook installer is idempotent (running twice doesn't duplicate)
- ✅ Unit/integration tests use a temp git repo; no taint of host repo state
**References**: [R01 §Git discipline / §wkas diff / §pre-commit hook](../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Worktree create/remove + branch ops

**Goal**: Manage `topic/<slug>` branches and per-topic worktrees.

**Implementation Logic**:
1. `pub fn create_topic_branch(repo: &Repository, slug: &str) -> Result<()>` creates `topic/<slug>` from current `main` HEAD (refuses if branch exists or working tree is dirty).
2. `pub fn create_worktree(repo: &Repository, slug: &str) -> Result<PathBuf>` invokes `git worktree add <project>/.wkas/worktrees/<slug> topic/<slug>`. Returns the worktree path.
3. `pub fn remove_worktree(repo: &Repository, slug: &str) -> Result<()>` invokes `git worktree remove`.
4. `pub fn ensure_gitignore_entry(project_root: &Path)` adds `.wkas/worktrees/` to `.gitignore` (idempotent).
5. `git2` crate doesn't directly support `git worktree add`; shell out to `git` CLI for those subcommands and use `git2` for branch creation/inspection.
6. Tests use a temp git repo created via `tempfile::tempdir()` + `git init`.

**Deliverables**: `src/git_ops.rs` with `create_topic_branch`, `create_worktree`, `remove_worktree`, `ensure_gitignore_entry`. `tests/git_worktree.rs`.
**Consistency Checks**: `cargo test --release git_worktree` (expected: PASS)
**Commit**: `feat(working-async): add worktree-per-topic management`

---

## Step 2: Snapshot refs for `wkas diff`

**Goal**: Write and read content snapshots of PI files at `refs/wkas/snapshots/<topic>/<NNN>` without polluting `git log`.

**Implementation Logic**:
1. `pub fn write_pi_snapshot(repo: &Repository, slug: &str, cycle: u32, files: &[(&Path, Vec<u8>)]) -> Result<Oid>` builds a tree containing INTENT/INBOX/QUESTIONS/STATUS as blobs, writes the tree, creates a commit pointing at it (tree-only, no parent), updates ref `refs/wkas/snapshots/<slug>/<NNN>` to point at the commit.
2. `pub fn read_pi_snapshot(repo: &Repository, slug: &str, cycle: u32) -> Result<Vec<(PathBuf, Vec<u8>)>>` resolves the ref and returns the file contents.
3. `pub fn diff_pi_snapshot(repo: &Repository, slug: &str, from_cycle: u32, to_cycle: Option<u32>) -> Result<DiffOutput>` computes a textual diff between two snapshots (or current vs snapshot if `to_cycle` is None).
4. Implement `SnapshotLoader` trait from `module_state` over this module.
5. Tests round-trip a snapshot and verify diff output for representative edits.

**Deliverables**: `src/git_ops.rs` extended with `write_pi_snapshot`, `read_pi_snapshot`, `diff_pi_snapshot`, impl `SnapshotLoader`. `tests/git_snapshots.rs`.
**Consistency Checks**: `cargo test --release git_snapshots` (expected: PASS)
**Commit**: `feat(working-async): add hidden snapshot refs for PI file diffs`

---

## Step 3: Cycle boundary tagging

**Goal**: Create lightweight tag `cycle/<topic>/<NNN>` at the cycle's final commit.

**Implementation Logic**:
1. `pub fn tag_cycle(repo: &Repository, slug: &str, cycle: u32, commit: Oid) -> Result<()>` creates the lightweight tag.
2. `pub fn list_cycle_tags(repo: &Repository, slug: &str) -> Result<Vec<(u32, Oid)>>` enumerates tags matching the pattern.
3. Tests cover tag creation + enumeration + idempotent retry behavior (creating an existing tag returns AlreadyExists error, not a panic).

**Deliverables**: `src/git_ops.rs::tag_cycle`, `list_cycle_tags`. `tests/git_tags.rs`.
**Consistency Checks**: `cargo test --release git_tags` (expected: PASS)
**Commit**: `feat(working-async): add lightweight tagging for cycle boundaries`

---

## Step 4: Pre-commit hook installer

**Goal**: Install `.git/hooks/pre-commit` idempotently with a `wkas validate` invocation.

**Implementation Logic**:
1. `pub fn install_precommit_hook(project_root: &Path) -> Result<HookInstallResult>` writes `.git/hooks/pre-commit` (mode 0755) with content:
   ```sh
   #!/usr/bin/env bash
   set -e
   exec wkas validate
   ```
2. Idempotency: if the hook already exists with a `# wkas-managed` marker line, skip (return `Already`). If it exists without the marker, refuse to overwrite — print "wkas: pre-commit hook present but not managed by wkas; back up and re-run with --force-hook" to stderr (return `ConflictRequiresForce`).
3. `--force-hook` global flag overrides; logs the overwrite.
4. Tests use a temp git repo + `tempfile::tempdir()`.

**Deliverables**: `src/git_ops.rs::install_precommit_hook`, `HookInstallResult` enum. `tests/git_hooks.rs`.
**Consistency Checks**: `cargo test --release git_hooks` (expected: PASS)
**Commit**: `feat(working-async): add idempotent pre-commit hook installer`
