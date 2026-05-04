# ref_git_discipline

**Goal**: Author `references/git-discipline.md` — branching, worktree-per-active-topic, multi-commit cycles, cycle tags, snapshot refs, compatibility with `managing-roadmaps` and `committing-changes`.
**Pre-conditions**:
- [ ] Branch `task/ref-git-discipline` from `milestone/working-async-skill`
- [ ] `skill_md` leaf scaffolded references directory
**Success Gates**:
- ✅ `references/git-discipline.md` exists, ~120–200 lines
- ✅ Documents the branch hierarchy (`main`, `topic/<slug>`, optional `topic/<slug>/roadmap/<r>`)
- ✅ Documents worktree-per-active-topic at `<project>/.wkas/worktrees/<slug>/` and the `.gitignore` entry
- ✅ Documents per-cycle commits (multiple, each per `committing-changes`) + the boundary commit + tag
- ✅ Documents the hidden `refs/wkas/snapshots/<topic>/<NNN>` refs and how `wkas diff` uses them
- ✅ Explicit non-conflict statement with `managing-roadmaps` (silent on branching) and `committing-changes` (governs commit messages, untouched)
**References**: [R01 §Git discipline / §Branches + worktrees / §Hidden snapshot refs](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author git-discipline.md

**Goal**: Write the doc.

**Implementation Logic**:
1. Sections (in order):
   - **Branch hierarchy**: `main` (stable), `topic/<slug>` (per topic), `topic/<slug>/roadmap/<roadmap-slug>` (optional, when a roadmap warrants isolation). Always `--no-ff` on merge to preserve narrative.
   - **Worktrees**: `wkas init` creates `<project>/.wkas/worktrees/<slug>/` checked out to `topic/<slug>`. `.wkas/worktrees/` added to `.gitignore` (idempotent). The PI's main working tree is undisturbed; LLM cycles run in the worktree.
   - **Commits within a cycle**: multiple commits per cycle is the norm; each follows `committing-changes` discipline (Conventional Commits, scope = topic slug, WHY-focused). Examples.
   - **Cycle boundary marker**: final commit `chore(<slug>): close cycle-NNN` + lightweight tag `cycle/<slug>/<NNN>`. Both required for replay (`git checkout cycle/<slug>/<NNN>` reproduces the cycle exactly).
   - **Snapshot refs**: `wkas begin-cycle` writes a tree-only commit holding INTENT/INBOX/QUESTIONS/STATUS at `refs/wkas/snapshots/<slug>/<NNN>`. Kept out of `git log` (separate ref namespace). `wkas diff` reads these refs to produce PI-edit diffs across cycles. `git gc` configuration warning: pin the namespace with `gc.reflogExpireUnreachable = never` for `refs/wkas/snapshots/*` to prevent pruning.
   - **Compatibility note**: `managing-roadmaps` is silent on branching — no conflict. `committing-changes` governs message content — `wkas` only generates messages compatible with that skill (see `existing_skill_xrefs` in roadmap). `working-async` adds branching + worktree + tag conventions; it does not modify either sibling skill.
   - **Sensitive-file rules** apply unchanged from `committing-changes`. `wkas finish-cycle` does not bypass secret-scan logic.

**Deliverables**: `skills/working-async/references/git-discipline.md` (~120–200 lines).
**Consistency Checks**: `test $(grep -c '^## ' skills/working-async/references/git-discipline.md) -ge 6 && grep -q 'git worktree' skills/working-async/references/git-discipline.md && grep -q 'refs/wkas/snapshots' skills/working-async/references/git-discipline.md` (expected: PASS)
**Commit**: `feat(working-async): write git-discipline reference`
