# Install And Uninstall

**Goal**: The plugin is proven to install from the org catalogue, and the dangling local skill symlinks are removed only after that proof.
**Pre-conditions**:
- [ ] The Nest pull request is merged and `cracking-shells` resolves to Nest
- [ ] `~/.claude/skills/umbod` and `~/.claude/skills/umbod-setup` are symlinks into the vanished `Documents/explore/async_work_style` path
**Success Gates**:
- ✅ `claude plugin marketplace update cracking-shells` succeeds and `claude plugin install umbod@cracking-shells` reports it installed
- ✅ `claude plugin list` shows `umbod`, and both the `umbod` and `umbod-setup` skills resolve from the plugin cache
- ✅ `~/.claude/skills/umbod` and `~/.claude/skills/umbod-setup` no longer exist, and nothing else under `~/.claude/skills` changed
- ✅ Every campaign node is `done` or `blocked` with a reason, and the campaign README's Success Gates are all applied
**References**: [R01 §"Phase 3"](~/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md)

## Step 1: Record the catalogue install
**Goal**: Prove the published artifact installs the way a user will install it, before removing the local copy.
**Implementation Logic**:
`claude plugin marketplace update cracking-shells`, then `claude plugin install umbod@cracking-shells`. Confirm with `claude plugin list`, and resolve each skill from the plugin cache under `~/.claude/plugins/` rather than from the old symlink. If the marketplace still points at an older registration of the name, remove and re-add it, as Nest's migration note says. Record the installed version, the plugin root and both skill paths here.
**Deliverables**: this leaf — installed version, plugin root, both skill paths
**Consistency Checks**: `claude plugin list 2>/dev/null | grep -q umbod` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the catalogue install`

## Step 2: Remove the dangling local skills and close the campaign
**Goal**: Leave exactly one installation of the skills on the machine, and a campaign record that says what was and was not verified.
**Implementation Logic**:
Remove only the two dangling symlinks (`rm ~/.claude/skills/umbod ~/.claude/skills/umbod-setup`); touch nothing else under `~/.claude/skills`, whose other entries are unrelated. Re-run `claude plugin list` and a skill-resolution check to prove the plugin copy is now the only one. Then close the campaign: `dirtree-rdm update` every node to `done` (or `blocked`, with the reason in the Progress notes), tick the campaign README's Success Gates that passed, and write in the Gotchas what is verified end to end (Claude Code install, release artifacts) versus written to specification only (Codex and Agent Plugins 1.0 clients).
**Deliverables**: this leaf — the closure record; the campaign README — every gate applied and the Gotchas verification note
**Consistency Checks**: `[ ! -e "$HOME/.claude/skills/umbod" ] && [ ! -e "$HOME/.claude/skills/umbod-setup" ]` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): close the campaign`

## State (2026-12-08)

Blocked on https://github.com/CrackingShells/Nest/pull/1 merging: `cracking-shells` still
resolves to the catalogue without `umbod`, so `claude plugin install umbod@cracking-shells`
cannot succeed yet. The install path itself is already proven — the identical `url`-shaped
entry installed `umbod` at `0.13.0` from a throwaway marketplace, with both skills resolving
from `~/.claude/plugins/cache/`, and the probe was removed afterwards.

Both dangling symlinks (`~/.claude/skills/umbod`, `~/.claude/skills/umbod-setup`) point at
the vanished `<old-checkout>` and are still in place. They are inert — they resolve to
nothing — so removing them before the catalogue install would buy nothing and would lose the
one piece of evidence that those two entries were dangling rather than working. They are
removed in step 2, after step 1 succeeds.

## Outcome (2026-12-08)

Nest#1 merged as `7ddd837`. Then:

- `claude plugin marketplace update cracking-shells` → `Successfully updated marketplace`;
- `claude plugin install umbod@cracking-shells` → `Successfully installed plugin … (scope: user)`;
- `claude plugin list` → `umbod@cracking-shells`, version `0.13.0`, scope user, enabled;
- `claude plugin details umbod` → component inventory `Skills (2) umbod, umbod-setup`, no
  hooks, no MCP servers;
- both skills read from `~/.claude/plugins/cache/cracking-shells/umbod/0.13.0/skills/`, whose
  `.claude-plugin/plugin.json` says `name: umbod`, `version: 0.13.0`, `skills: ./skills/`.

The two symlinks under `~/.claude/skills` were **already absent** when this step ran; this
session did not remove them, and it records that rather than claiming the deletion. Nothing
else in `~/.claude/skills` changed: the directory still holds exactly `japanese-tutor`,
`logging-agentic-usage`, `scheduling-work`, `synced` and `using-rivault`, so the plugin copy
is now the only installation of the umbod skills on the machine.

