# Nest Listing

**Goal**: `umbod` is listed in both Nest catalogues, in the same order, pointing at the plugin root now on `main`.
**Pre-conditions**:
- [ ] `landing` merged: the plugin root is on `CrackingShells/Umbod`'s default branch
- [ ] `CrackingShells/Nest` cloned on a branch off its `main`, with the `claude` CLI available for validation
- [ ] The catalogue files still name `cracking-shells` and carry no `version`, `ref` or `sha` on any entry
**Success Gates**:
- ✅ `.claude-plugin/marketplace.json` and `.agents/plugins/marketplace.json` each contain one `umbod` entry, at the same position, sourced from `https://github.com/CrackingShells/Umbod.git`
- ✅ The Codex entry carries `policy` with `installation: AVAILABLE` and `authentication: ON_INSTALL`, plus a `category`
- ✅ `claude plugin validate .` passes in the Nest checkout
- ✅ Nest's README table has a row for `umbod`
**References**: [R01 §"Phase 3"](~/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md); Nest's own "Adding a plugin" section

## Step 1: List the plugin in both catalogues
**Goal**: One catalogue entry per client, ordered identically, that a client can resolve without a version pin.
**Implementation Logic**:
In the Nest clone, append one entry to `.claude-plugin/marketplace.json` (`name: "umbod"`, the `url` source above, `displayName: "Umbod"`, the same description as the plugin manifest, `category: "Productivity"`) and the mirrored entry to `.agents/plugins/marketplace.json`, adding `policy` with `installation: AVAILABLE` and `authentication: ON_INSTALL` (the only values the Codex schema accepts). Both lists keep the same order. No `version`, `ref` or `sha`: Claude Code resolves each plugin's own `plugin.json` version and Codex keys its reinstall gate on it, so a catalogue pin would create a second source of truth.
**Deliverables**: `.claude-plugin/marketplace.json` — the `umbod` entry; `.agents/plugins/marketplace.json` — the mirrored entry with `policy`
**Consistency Checks**: `python3 -c "import json; a=json.load(open('.claude-plugin/marketplace.json')); b=json.load(open('.agents/plugins/marketplace.json')); na=[p['name'] for p in a['plugins']]; nb=[p['name'] for p in b['plugins']]; assert na==nb and na.count('umbod')==1 and all('version' not in p for p in a['plugins'])"` (expected: PASS)
**Commit**: `feat(marketplace): list the umbod plugin in the org catalogue`

## Step 2: Add the catalogue row
**Goal**: Let a reader find the plugin without opening either JSON file.
**Implementation Logic**:
Add one row to Nest's README table, in the table's own column layout and next to the other product plugins rather than appended after the maintainer-only ones: `` | `umbod` | Umbod | FSM-governed asynchronous delegated work between a principal and an agent. | ``. The description is copied from the manifest so the catalogue and the plugin say the same thing.
**Deliverables**: `README.md` — the `umbod` table row
**Consistency Checks**: `grep -q 'umbod' README.md` (expected: PASS)
**Commit**: `docs(marketplace): add umbod to the catalogue table`

## Step 3: Validate and hand the pull request to the PI
**Goal**: Leave Nest's maintainer a green pull request rather than a push.
**Implementation Logic**:
Run `claude plugin validate .` in the Nest checkout and fix anything it reports. Open a pull request against Nest's `main` titled `merge(catalogue): list the umbod plugin`, whose body states why (a new CrackingShells plugin exists), what lands (two catalogue entries plus the README row) and the verification (`claude plugin validate`, the JSON consistency check). Nest's catalogue is machinery, so this is a Reviewed PR: record the URL here and hand it to the PI; this session does not merge it.
**Deliverables**: the Nest pull request; this leaf's record of its URL
**Consistency Checks**: `gh pr view --repo CrackingShells/Nest --json title --jq .title | grep -qx 'merge(catalogue): list the umbod plugin'` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the nest pull request`

## Outcome (2026-12-08)

Pull request: https://github.com/CrackingShells/Nest/pull/1, branch `feat/add-umbod`, two
commits (`f36c716` the two catalogue entries, `8c0c8d1` the README row).

`claude plugin validate .` passes on the Nest checkout. The catalogue consistency check
passes: `umbod` appears exactly once in each file at the same position (before
`colgrep-mcp`), both sources are `{"source": "url", "url":
"https://github.com/CrackingShells/Umbod.git"}`, the Codex entry carries `policy`
`AVAILABLE`/`ON_INSTALL`, no entry in either file grew a `version` pin, and every name
the two lists share appears in the same order (the Codex list legitimately omits
`murmuration`, which is Claude Code only).

The entry shape was proven before merge, without waiting for it: a throwaway marketplace
carrying exactly this `url`-shaped entry installed `umbod` from GitHub at `0.13.0`, and
both `skills/umbod/SKILL.md` and `skills/umbod-setup/SKILL.md` resolved from the plugin
cache under `~/.claude/plugins/cache/umbod-url-probe/umbod/0.13.0/`. The probe was then
uninstalled and its marketplace removed.

Merging Nest's pull request is the PI's: this session does not merge another repository's
machinery change.

