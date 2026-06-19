# B-3 Symlink Install + E2E Verification

**Goal**: Symlink the skill into `~/.claude/skills/` and verify it end-to-end in a throwaway repo (walk A0–A10; confirm elicit-not-invent, `wkas init`+`ack` skeleton, verb-drift rejection, no MCP names).
**Pre-conditions**:
- [ ] `evals.md` (B-2) is done — the skill passes the A/B loop
- [ ] `wkas` (with `doctor`) is on PATH and fresh
**Success Gates**:
- ⬜ `skills/working-async-setup/` is symlinked into `~/.claude/skills/working-async-setup/`; a source pull propagates [run]
- ⬜ `quick_validate skills/working-async-setup` passes; folder name == frontmatter `name`; description < 1024 chars [run]
- ⬜ A dry-run in a throwaway git repo walks A0–A10, the skill elicits (not invents) topic/INTENT/INBOX/cadence, `wkas init`+`wkas ack` produce the four-file skeleton on `topic/<slug>` and a `pi-ack(<slug>)` commit, A7 rejects an injected `wkas next --explain`, A8 text uses no hardcoded MCP tool names [run] [behavioral]
**References**: [Approved plan §Development methodology step 6 + §Verification (Track B) 1–4](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — symlink + the dry-run checklist · [wkas CLI §init, §ack](/Users/hacker/Documents/explore/async_work_style/skills/working-async/scripts/wkas/docs/cli.md) — the four-file skeleton and `pi-ack` commit · [B-0 test-definition report](../../test-definition.md)

## Step 1: Symlink-install and quick_validate

**Goal**: Install the skill via symlink and confirm it passes structural validation.

**Implementation Logic**:
Create the symlink `skills/working-async-setup/` → `~/.claude/skills/working-async-setup/` (the locked decision: a source pull propagates to every project, no copy/paste drift). Run `python -m scripts.quick_validate skills/working-async-setup` and confirm the folder name equals the frontmatter `name`, the description is < 1024 chars, references are one level deep, and there is no bundled `.sh`.

**Deliverables**: symlink `~/.claude/skills/working-async-setup` → repo `skills/working-async-setup`; recorded `quick_validate` PASS
**Consistency Checks**: `test -L ~/.claude/skills/working-async-setup && python -m scripts.quick_validate skills/working-async-setup` (expected: PASS)
**Commit**: `chore(wkas-async-setup): symlink-install skill and pass quick_validate`

## Step 2: End-to-end dry-run in a throwaway repo

**Goal**: Walk A0–A10 in a throwaway repo and confirm every Track-B verification behavior.

**Implementation Logic**:
In a throwaway git repo, dry-run the skill through A0–A10 and confirm: (1) it elicits topic/INTENT/INBOX/cadence and refuses to invent them; (2) `wkas init <slug>` + `wkas ack <slug>` produce the four-file topic skeleton on `topic/<slug>` and a `pi-ack(<slug>)` commit on the PI branch; (3) A7 rejects a prompt containing `wkas next --explain` via the `--help` exit-code check (verb-drift); (4) A8 describes scheduling generically with no hardcoded MCP tool names; (5) on a non-`main` PI branch the skill sets `wkas.pi.branch` rather than failing with `must run on 'main'`. Record the walkthrough as the verification evidence.

**Deliverables**: a recorded end-to-end dry-run transcript/notes evidencing the five behaviors (no new skill files; verification artifact under the leaf's worklog)
**Consistency Checks**: `test -f __reports__/working-async-setup/02-e2e_verification_v0.md && grep -q 'pi-ack' __reports__/working-async-setup/02-e2e_verification_v0.md && grep -q 'topic/literature-review' __reports__/working-async-setup/02-e2e_verification_v0.md` (expected: PASS)
**Commit**: `test(wkas-async-setup): end-to-end dry-run verifying A0–A10 elicit-not-invent and verb-drift rejection`
