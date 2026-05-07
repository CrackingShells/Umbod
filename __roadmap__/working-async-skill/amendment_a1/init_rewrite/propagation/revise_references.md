# Revise reference docs for runtime-managed worktrees

**Goal**: Rewrite the four affected reference docs (`folder-spec.md`, `git-discipline.md`, `cycle-protocol.md`, `wkas-cli.md`) to describe `wkas init`'s on-main scaffolding, runtime-managed worktrees, the new `wkas ack` commit behavior, and the corrected close semantics.
**Pre-conditions**:
- [ ] Branch `task/a1-revise-references` from `milestone/working-async-skill`
- [ ] All P1 + P2 leaves are done (impl reflects what the docs will describe)
**Success Gates**:
- ⬜ `references/folder-spec.md` shows `__threads__/<topic>/` at project root explicitly visible from main; cross-link to git-discipline notes worktrees as runtime-managed
- ⬜ `references/git-discipline.md` Worktrees section rewritten: `wkas` does not own worktree lifecycle; the runtime owns it; topic/<slug> branch is the git-history isolation; merge --no-ff at close
- ⬜ `references/cycle-protocol.md` Step 0 says `wkas wake` returns manifest paths; runtime is responsible for invoking the agent inside a worktree of `topic/<slug>`
- ⬜ `references/wkas-cli.md` `init` / `wake` / `close` / `ack` / `pause` entries reflect post-A1 behavior; `pi-ack` commit type documented in the commit-format note
- ⬜ `! grep -qE 'wkas init creates a worktree|\.wkas/worktrees/<slug>/' skills/working-async/references/*.md` (PASS)
**References**: [R01 gap analysis](../../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — what was wrong, [R02 architecture](../../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — corrected design

---

## Step 1: Revise folder-spec.md

**Goal**: Make `__threads__/<topic>/` placement at project root unambiguous; clarify that worktrees are runtime-owned.

**Implementation Logic**:
1. In `references/folder-spec.md`: in the layout section, the directory tree already shows `__threads__/<topic>/` at project root — keep it. Add an explicit sentence: "These four files live at project root on main, just like `__roadmap__/` and `__reports__/`. They are visible from any branch checkout (main or a topic worktree spawned by the runtime)."
2. In the role-asymmetry table: clarify that PI edits happen at the project-root path on main, not inside any worktree.
3. Cross-link the "Worktrees are runtime-owned" line in `git-discipline.md`.

**Deliverables**: `references/folder-spec.md` (edits to layout + role asymmetry + cross-links).
**Consistency Checks**: `grep -q 'project root on main' skills/working-async/references/folder-spec.md` (expected: PASS)
**Commit**: `docs(working-async): folder-spec — make on-main placement explicit`

---

## Step 2: Rewrite git-discipline.md Worktrees section

**Goal**: Re-anchor worktree ownership to the runtime; preserve cycle-tag, snapshot-ref, and branch-merge content.

**Implementation Logic**:
1. In `references/git-discipline.md` Worktrees section: rewrite to: "**Worktrees are runtime-owned, not `wkas`-owned.** The runtime that fires the LLM cycle agent (Cowork scheduled task / `claude --print` / cron) creates a worktree of `topic/<slug>` at a path of its choosing, invokes the agent inside it, and may remove the worktree afterward. `wkas init` does not create a worktree; `wkas close` does not remove one. PI's main checkout carries `__threads__/<slug>/` directly — no `.wkas/worktrees/` indirection. The topic branch's purpose is to isolate cycle commits in git history; merge `--no-ff` to main at close to fold the cycle history back."
2. Drop any `gitGraph` or diagram showing `.wkas/worktrees/<slug>/`; replace with a simpler diagram showing main + topic/<slug> branches and the runtime's external worktree as a dotted "out of `wkas` scope" box.
3. Preserve the snapshot ref, cycle tag, and pre-commit hook sections.

**Deliverables**: `references/git-discipline.md` (Worktrees section rewritten; diagrams updated; rest preserved).
**Consistency Checks**: `! grep -qE '\.wkas/worktrees|wkas-managed worktree' skills/working-async/references/git-discipline.md` (expected: PASS)
**Commit**: `docs(working-async): git-discipline — runtime owns worktree lifecycle`

---

## Step 3: Revise cycle-protocol.md Step 0

**Goal**: Clarify that `wkas wake` returns manifest paths only.

**Implementation Logic**:
1. In `references/cycle-protocol.md` §"Step 0 — Topic selection": rewrite the CLI behavior list. Drop "switches the working tree to topic worktree". Replace with: "Returns the chosen topic, branch name, and the manifest paths to read in the documented order. The runtime is responsible for invoking the cycle agent inside a worktree of `topic/<slug>`; `wkas wake` does not change cwd."
2. In §"Step 5 — Finish-cycle": confirm the close-time behavior matches the new contract (no worktree teardown by `wkas`).

**Deliverables**: `references/cycle-protocol.md` (Step 0 + Step 5 cross-checks).
**Consistency Checks**: `grep -q 'runtime is responsible for invoking' skills/working-async/references/cycle-protocol.md` (expected: PASS)
**Commit**: `docs(working-async): cycle-protocol — wake returns manifest, runtime owns cwd`

---

## Step 4: Revise wkas-cli.md per-command entries

**Goal**: Update `init`, `wake`, `close`, `ack`, and the commit-format paragraph.

**Implementation Logic**:
1. In `references/wkas-cli.md`:
   - `init` synopsis + behavior: drop "and worktree" from synopsis; behavior now says "scaffolds the four PI files into `<project>/__threads__/<topic>/` on main, commits them on main with `feat(<slug>): scaffold topic`, creates `topic/<slug>` from main HEAD, installs the pre-commit hook on first project use".
   - `wake` synopsis + behavior: remove worktree switch; "returns chosen topic, branch, manifest paths, auto-flips applied".
   - `close` behavior: "transitions state to closed; optionally merges `topic/<slug>` to main with `--no-ff`. The runtime is responsible for cleaning up its own worktree of `topic/<slug>` if it created one."
   - `ack` behavior: extend with the new commit step. "Writes a marker file recording PI acknowledgement; if any of `STATUS.md`/`INTENT.md`/`INBOX.md`/`QUESTIONS.md` differs from HEAD, also commits those four files on main with `pi-ack(<slug>): <summary>`. Multiple back-to-back runs without edits commit nothing further (idempotent)."
   - `pause` behavior: drop any worktree mention if present.
   - In the commit-format-note paragraph: add `pi-ack` to the legal commit-type list with a `git log --grep='^pi-ack'` example.

**Deliverables**: `references/wkas-cli.md` (entries for `init`, `wake`, `close`, `ack`, `pause` revised; `pi-ack` documented).
**Consistency Checks**: `grep -q 'pi-ack' skills/working-async/references/wkas-cli.md && ! grep -qE 'creates a worktree|\.wkas/worktrees' skills/working-async/references/wkas-cli.md` (expected: PASS)
**Commit**: `docs(working-async): wkas-cli — revise init/wake/close/ack for post-A1 behavior`
