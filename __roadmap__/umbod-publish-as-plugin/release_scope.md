# Release Scope

**Goal**: The bump policy and the changelog describe the whole umbod plugin and live where a reader of the repository root expects them.
**Pre-conditions**:
- [ ] `skills/umbod/scripts/umbod/cliff.toml` and `CHANGELOG.md` exist; `git cliff --version` is 2.13.1
- [ ] `milestone/umbod-publish-as-plugin` exists off `main`
**Success Gates**:
- ⬜ `cliff.toml` sits at the repository root and `git ls-files | grep -c 'scripts/umbod/cliff.toml'` is 0
- ⬜ `git cliff --bumped-version --include-path "skills/**"` run from the root prints `v0.12.0` before the campaign's release-type commit lands
- ⬜ `CHANGELOG.md` sits at the root and its `0.12.0` section is byte-identical to the pre-move copy
- ⬜ Regenerating the changelog twice produces no diff
**References**: [R03 semver policy](/Users/hacker/Documents/src/CrackingShells/Umbod/skills/umbod/scripts/umbod/docs/semver-policy.md) — the path-scoped bump experiment and its two amendments

## Step 1: Move the changelog configuration to the repository root
**Goal**: Make the bump policy runnable from the root, where `tools/release.py` and CI already stand.
**Implementation Logic**:
`git mv skills/umbod/scripts/umbod/cliff.toml cliff.toml`. Rewrite only the header comment and the changelog header text: the changelog now belongs to the umbod **plugin** (crate plus both skills), the scope flag is `--include-path "skills/**"` plus the plugin manifests, and every command runs from the repository root. Leave `commit_parsers` and `[bump]` untouched: they encode the derived vocabulary, and changing them here would silently alter every future bump. Keeping the old copy would let two configs drift.
**Deliverables**: `cliff.toml` — `[changelog] header`, `[git] commit_parsers`, `[bump]` (tree unchanged)
**Consistency Checks**: `git cliff --bumped-version --include-path "skills/**" | tail -1 | grep -qx v0.12.0` (expected: PASS)
**Commit**: `build(release): move the changelog configuration to the repository root`

## Step 2: Regenerate the changelog for the whole plugin
**Goal**: One changelog at the root whose history matches the tags, with no release note lost in the move.
**Implementation Logic**:
`git mv skills/umbod/scripts/umbod/CHANGELOG.md CHANGELOG.md`, then regenerate **without** `--tag`: the newest section is already a real tag, and passing it re-dates that section to the day of the run (observed: `0.12.0` moved from 2026-12-01 to the run date). The release script passes `--tag` only for the version it is cutting. Diff the result against the pre-move file: the header prose changes, four older sections the crate-scoped file had dropped reappear, and the widened scope adds the `wkas-async-setup` entries — no existing entry may disappear. Regenerate a second time and require an empty diff; a generator that is not idempotent cannot be run by CI.
**Deliverables**: `CHANGELOG.md` — sections `0.1.0` through `0.12.0`
**Consistency Checks**: `cp CHANGELOG.md /tmp/changelog.once && git cliff --tag v0.12.0 --output CHANGELOG.md --include-path "skills/**" && diff -q CHANGELOG.md /tmp/changelog.once` (expected: PASS)
**Commit**: `build(release): regenerate the changelog for the whole plugin`
