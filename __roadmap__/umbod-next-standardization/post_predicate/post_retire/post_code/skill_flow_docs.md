# Skill flow docs

**Goal**: Rewrite the umbod skill's canonical cycle flow from `wake → …` to `next → read manifest → diff → begin-cycle → …`.
**Pre-conditions**:
- [ ] Code leaves merged (behavior is final). Runs in parallel with `cli_reference_docs` and `test_realignment`.
**Success Gates**:
- ⬜ `SKILL.md` + `references/*` describe the `umbod next → begin-cycle` path and the ack-gated `needs-pi-review` semantics [static]
- ⬜ no `umbod wake` reference in `skills/umbod/SKILL.md` or `skills/umbod/references/*` [static]
**References**: [R01 §Surface 2 umbod skill docs](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — file list and line anchors

## Step 1: Rewrite SKILL.md + references
**Goal**: One consistent selection story across the skill.
**Implementation Logic**:
Update the canonical flow at `SKILL.md:48,52,81`; `references/cycle-protocol.md` (mermaid `:35`, steps `:48,52,…`); `references/folder-spec.md:164-233` (state/eligibility semantics — drop "auto-flip at wake", state that `needs-pi-review` requires `umbod ack`, blocked-ness is derived from open hard questions); `references/umbod-patterns.md` (command table + examples); `references/honesty-contract.md:123,151`; `references/git-discipline.md:231,277`.
**Deliverables**: `skills/umbod/SKILL.md`, `skills/umbod/references/{cycle-protocol,folder-spec,umbod-patterns,honesty-contract,git-discipline}.md`.
**Consistency Checks**: `! grep -rq 'umbod wake' skills/umbod/SKILL.md skills/umbod/references` (expected: PASS)
**Commit**: `docs(umbod-skill): standardize cycle flow on next → begin-cycle`
