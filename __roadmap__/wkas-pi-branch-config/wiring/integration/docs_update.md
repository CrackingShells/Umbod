# Docs update

**Goal**: Document the configurable PI working branch across the PI-facing and conceptual docs.
**Pre-conditions**:
- [ ] `init_gating` and `cycle_merges` done (behavior settled)
**Success Gates**:
- ⬜ `wkas.pi.branch` and its `main` default appear in `cli.md`, `git-discipline.md`, and `SKILL.md`: `grep -rl "wkas.pi.branch" docs/cli.md ../../references/git-discipline.md ../../SKILL.md` `[static]`
**References**: `scripts/wkas/docs/cli.md` (PI command reference — many "must run on `main`" lines); `references/git-discipline.md` §4b and branch-roles table (conceptual `main ⇄ topic` model); `SKILL.md` (setup/config area where `wkas.agent.*` guidance lives)

## Step 1: document wkas.pi.branch
**Goal**: Name the new config key and soften the hardcoded-`main` language to "configurable, default `main`".
**Implementation Logic**:
The default stays `main`, so most `main` mentions remain accurate — make targeted edits, not a sweep. In `scripts/wkas/docs/cli.md`: add one short paragraph near the top documenting `wkas.pi.branch` (git config, default `main`, set per repo via `git config wkas.pi.branch dev`), and soften the most prominent "must run on `main`" lines to "must run on the PI working branch (default `main`)". In `references/git-discipline.md`: note in §4b and the branch-roles table that `main` is the *default* PI working branch, configurable via `wkas.pi.branch`. In `SKILL.md`: add one line in the config/setup area pointing at `wkas.pi.branch` alongside the existing `wkas.agent.*` guidance.
**Deliverables**: `scripts/wkas/docs/cli.md` (`wkas.pi.branch` paragraph + softened gate language), `references/git-discipline.md` (§4b + branch-roles note), `SKILL.md` (config line)
**Consistency Checks**: `grep -rl "wkas.pi.branch" docs/cli.md ../../references/git-discipline.md ../../SKILL.md` (expected: PASS)
**Commit**: `docs(wkas-pi-branch-config): document configurable PI working branch`
