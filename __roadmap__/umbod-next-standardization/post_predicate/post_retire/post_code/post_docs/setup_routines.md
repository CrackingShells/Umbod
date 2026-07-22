# Setup routines

**Goal**: Realign the umbod-setup routine templates and evals to select via `umbod next`; drop the `wake <slug>` correction blocks.
**Pre-conditions**:
- [ ] `cli_reference_docs` merged (verb surface final)
**Success Gates**:
- ⬜ `routine-prompt.md` / `preflight.md` select topics via `umbod next`; no `umbod wake <slug>` correction blocks remain [static]
- ⬜ `evals/evals.json` exercises the `next`/`begin-cycle` surface (no `wake`) [static]
- ⬜ every `umbod <verb>` referenced in `skills/umbod-setup/references/*` passes `--help` (exit 0) [run]
**References**: [R01 §Surface 3 setup routines](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — in-repo skill; `~/.claude/skills/umbod-setup` is a symlink

## Step 1: Realign routines + evals
**Goal**: The scheduled-routine authoring path uses `umbod next`.
**Implementation Logic**:
Replace the `wake` selection step with `umbod next` and remove the `wake <slug>` positional-form correction blocks: `references/routine-prompt.md` (`:31,33,57,84,97-100,120,129`), `references/preflight.md` (`:95-96,109,129,150`), `references/setup-interview.md:59`. Rewrite the wake-surface eval at `evals/evals.json:108-129` for the `next`/`begin-cycle` world. Keep the existing `begin-cycle` wiring.
**Deliverables**: `skills/umbod-setup/references/{routine-prompt,preflight,setup-interview}.md`, `skills/umbod-setup/evals/evals.json`.
**Consistency Checks**: `! grep -rq 'umbod wake' skills/umbod-setup` (expected: PASS)
**Commit**: `docs(umbod-setup): route selection through umbod next`
