# Packaging

**Goal**: The repository is a hub-mode plugin: one spec, two generated manifests, an AGPL-3.0 license and a vendored structure checker.
**Pre-conditions**:
- [ ] `LICENSE` absent and `skills/umbod/scripts/umbod/Cargo.toml` still declares `MIT OR Apache-2.0`
- [ ] The installed `spawning-agent-plugins` skill exposes `scripts/spawn_plugin.py` and `scripts/check_plugin.py`
- [ ] `milestone/umbod-publish-as-plugin` exists off `main`
**Success Gates**:
- ⬜ `plugin.json` and `.claude-plugin/plugin.json` both carry the `Cargo.toml` version and the same `name`
- ⬜ `python3 tools/check_plugin.py --root . --spec plugin.spec.json` exits 0
- ⬜ Neither `.claude-plugin/marketplace.json` nor `.agents/plugins/marketplace.json` exists (hub mode suppresses both)
- ⬜ `LICENSE` is the AGPL-3.0 text and `cargo metadata` reports `agpl-3.0-or-later`
**References**: [R01 §"Decisions"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — license, plugin shape, hub mode; campaign Gotchas §LOCKED DECISIONS

## Step 1: License umbod under AGPL-3.0-or-later
**Goal**: Give the published repository the same license as every other CrackingShells plugin, before any manifest cites one.
**Implementation Logic**:
Copy the verbatim AGPL-3.0 text (the one Plumage, Pinion and colgrep-mcp publish) to `LICENSE`, replacing the crate's dual `MIT OR Apache-2.0` declaration in `skills/umbod/scripts/umbod/Cargo.toml`. One license for the whole repository: the plugin bundles both skills, and a package that ships under a different license than the repository it lives in is a contradiction a consumer cannot resolve. The crate is `publish = false`, so no crates.io consumer depends on the old declaration.
**Deliverables**: `LICENSE` — the full AGPL-3.0 text unchanged; `skills/umbod/scripts/umbod/Cargo.toml` — `package.license`
**Consistency Checks**: `cargo metadata --no-deps --format-version 1 --manifest-path skills/umbod/scripts/umbod/Cargo.toml | python3 -c "import json,sys; print(json.load(sys.stdin)['packages'][0]['license'])" | grep -qix 'AGPL-3.0-or-later'` (expected: PASS)
**Commit**: `build(plugin): license umbod under AGPL-3.0-or-later`

## Step 2: Describe the plugin in one spec
**Goal**: Record every plugin identity decision in a file the generator reads, instead of in a human's memory.
**Implementation Logic**:
Author `plugin.spec.json` as a single-plugin, hub-mode spec. `version_from` points at the crate manifest (`cargo:skills/umbod/scripts/umbod/Cargo.toml`) because that file is the one version the binary, the lock file and both manifests can agree on; `skills` is `./skills/` so both skills ship; `marketplace.hub` names `https://github.com/CrackingShells/Nest`, and `claude_marketplace.name` and `codex.marketplace_name` both stay `cracking-shells` — the recorded name of the marketplace Nest owns, never inferred from the repository. No `mcp`, `hooks` or `dev` section: there is no server to launch, no hook to fire, and maintenance knowledge is not shipped.
**Deliverables**: `plugin.spec.json` — keys `name`, `displayName`, `description`, `author`, `homepage`, `repository`, `license`, `keywords`, `version_from`, `ecosystems`, `skills`, `claude_marketplace`, `codex`, `marketplace`
**Consistency Checks**: `python3 -c "import json; s=json.load(open('plugin.spec.json')); assert s['marketplace']['hub'].endswith('/Nest'); assert s['skills']=='./skills/'; assert s['version_from'].startswith('cargo:'); assert s['license']=='AGPL-3.0-or-later'"` (expected: PASS)
**Commit**: `build(plugin): describe the umbod plugin in one spec`

## Step 3: Generate the two manifests
**Goal**: Make the repository installable by Claude Code, Codex and Agent Plugins 1.0 clients without inventing a second copy of the identity.
**Implementation Logic**:
Run the installed `spawn_plugin.py spawn --root . --spec plugin.spec.json`, dry run first, then for real. Inspect the output list: exactly `plugin.json` and `.claude-plugin/plugin.json` may be written. A `marketplace.json` in either ecosystem means the spec's hub mode did not take effect and the change must not be committed — two marketplaces named `cracking-shells` collide silently in Claude Code and fail in Codex. Commit only the two generated manifests.
This step is the campaign's release-type commit (`feat(plugin)`), and it only bumps because the unit's path list in `tools/release.py` covers the root manifests alongside `skills/**`: a unit scoped to `skills/` alone would see no released file change here and release nothing.
**Deliverables**: `plugin.json` — `$schema`, `name`, `version`, `description`, `author`, `homepage`, `repository`, `license`, `keywords`, `extensions["com.openai"].interface`; `.claude-plugin/plugin.json` — `displayName`, `skills`
**Consistency Checks**: `python3 -c "import json; p=json.load(open('plugin.json')); c=json.load(open('.claude-plugin/plugin.json')); assert p['name']==c['name']=='umbod'; assert p['version']==c['version']; assert c['skills']=='./skills/'"` (expected: PASS)
**Commit**: `feat(plugin): ship umbod as a plugin for three agent ecosystems`

## Step 4: Vendor the structure checker
**Goal**: Make the drift guard runnable by anyone who clones the repository, without the plugin skill installed.
**Implementation Logic**:
Copy `check_plugin.py` from the installed `spawning-agent-plugins` skill to `tools/check_plugin.py` verbatim, and its sibling `spawn_plugin.py` beside it: the spec-aware path of the checker imports `spawn_plugin` from its own directory, so the copy alone exits with `ModuleNotFoundError` the moment `--spec` is passed. Run the checker with `--spec plugin.spec.json`; without it, dev-plugin checks silently skip in exactly this tree shape. Record the invocation so CI and a human run the same command.
**Deliverables**: `tools/check_plugin.py` — `collect_problems`, `main`; `tools/spawn_plugin.py` — `load_spec`, `plugin_entries` (the vendored checker imports them)
**Consistency Checks**: `python3 tools/check_plugin.py --root . --spec plugin.spec.json` (expected: PASS)
**Commit**: `test(plugin): vendor the plugin structure checker`
