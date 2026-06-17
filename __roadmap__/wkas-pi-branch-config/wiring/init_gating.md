# Init gating

**Goal**: Gate `wkas init` on the configured working branch, consistent with the other PI commands.
**Pre-conditions**:
- [ ] `resolver` done — `assert_head_on_working_branch` available
**Success Gates**:
- ⬜ `cargo build` green `[run]`
- ⬜ `assert_head_on_working_branch` is invoked in `src/commands/pi/init.rs`: `grep -n assert_head_on_working_branch src/commands/pi/init.rs` `[static]`
**References**: `src/commands/pi/init.rs` (opens repo line 143, `refuse_on_dirty_main` line 150, `# Errors` list lines 105-125, module doc line 1 — insertion point and docs to update); `src/commands/llm/begin_cycle.rs` §branch precondition (line 157, placement precedent — gate is the first check after opening the repo)

## Step 1: assert working branch in init
**Goal**: Refuse `init` when HEAD is not on the configured working branch.
**Implementation Logic**:
`wkas init` currently scaffolds/commits on whatever HEAD points at, with no branch gate — a PI on a protected `main` could scaffold where they cannot push. In `src/commands/pi/init.rs`, add `crate::git_ops::assert_head_on_working_branch(&repo)?` immediately after `Repository::open` (line ~148) and BEFORE `refuse_on_dirty_main` (line 150), mirroring `begin_cycle` where the branch precondition is the first check after opening the repo. Update init's module doc (line 1, "scaffold a new topic on `main`") to say the configured working branch (default `main`), and add a bullet to its `# Errors` list: `Returns [`WkasError::Refused`] when HEAD is not on the configured working branch`. The internal `refuse_on_dirty_main`/`commit_scaffold_on_main` helper names operate on HEAD and need no rename.
**Deliverables**: `src/commands/pi/init.rs` (added `assert_head_on_working_branch(&repo)?` call, updated module doc, new `# Errors` bullet)
**Consistency Checks**: `cargo build && grep -n assert_head_on_working_branch src/commands/pi/init.rs` (expected: PASS)
**Commit**: `feat(wkas-pi-branch-config): gate init on the configured working branch`
