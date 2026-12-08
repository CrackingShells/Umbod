# Housekeeping

**Goal**: This repository's local git state carries only live work, and agent state stays out of the index.
**Pre-conditions**:
- [x] `main` at `de6664a`, working tree clean
- [ ] `git worktree list` printed and every entry's gitdir resolved (this repository's `.git/worktrees/`, or a dangling link into the old path of this same clone)
**Success Gates**:
- ⬜ `git worktree list` reports this checkout only
- ⬜ `git branch | wc -l` is 3: `main` plus the two unmerged `claude/*` branches
- ⬜ `.gitignore` lists `.claude/worktrees/`, `.claire/worktrees/` and `dist/`, and nothing that would hide committed agent config
- ⬜ No path outside this repository was read, moved or deleted
**References**: [R01 §"Worktrees"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — ownership rule; campaign Gotchas §WORKTREES

## Step 1: Ignore local agent state, narrowly
**Goal**: Keep worktree copies and build output out of git without hiding configuration that agents need in a fresh worktree.
**Implementation Logic**:
Append `.claude/worktrees/`, `.claire/worktrees/` and `dist/` to `.gitignore`. The ignore file itself is tracked, so a rule written here reaches every worktree of every clone; a directory-level `.claude/` rule would also hide committed agent config (`.claude/settings.json`, hooks) that a fresh worktree then never receives. No `node_modules/` rule: this repository has no Node tooling (cocogitto is a Rust binary installed by its CI action). The existing root `/tests/` rule already covers the sandbox directories, and the crate's own `/target` rule stays where it is.
**Deliverables**: `.gitignore` — three added ignore patterns, no rule removed
**Consistency Checks**: `grep -c "worktrees/" .gitignore | grep -qx 2 && grep -qx "dist/" .gitignore` (expected: PASS)
**Commit**: `chore(repo): ignore local agent state and build output`

## Step 2: Remove this repository's dead worktrees and merged branches
**Goal**: Reclaim the 20 GB of dead worktree copies and leave only branches that carry unmerged work.
**Implementation Logic**:
1. `git worktree prune`, then read `git worktree list`.
2. For each remaining entry: resolve its gitdir and keep it only if it is inside this repository's `.git/worktrees/` or is a dangling link to the old path of this same clone; run `git -C <path> status --porcelain`. A non-empty status, or a gitdir belonging to another repository, stops that entry: report it and leave it untouched.
3. Remove the clean entries (the four `.claude/worktrees/*` holding ~20 GB, the empty `.claire/worktrees/*`, and the two clean detached checkouts under `~/Documents/tmp/claude-worktrees/async_work_style/`).
4. Delete every branch in `git branch --merged main` except `main` (82 expected). Deleting a merged branch loses nothing: its commits stay reachable from `main`. The two unmerged branches (`claude/umbod-init-status-reminder-6d7d58`, `claude/v0-9-1-release-cf3d99`) are kept and never pushed.
5. Record the counts in this leaf and in the campaign Progress table.
**Deliverables**: no new files — the campaign Progress row for this leaf, plus the counts recorded here
**Consistency Checks**: `[ "$(git worktree list | wc -l | tr -d ' ')" = "1" ] && [ "$(git branch --merged main | grep -vc '^\*' )" -le 1 ]` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the local cleanup`
