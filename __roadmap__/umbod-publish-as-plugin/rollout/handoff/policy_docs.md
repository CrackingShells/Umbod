# Policy Docs

**Goal**: A contributor, an installer and a future agent can derive the repository's rules and the release lifecycle from the documents it ships.
**Pre-conditions**:
- [ ] `release_pipeline` merged: `tools/release.py`, `cog.toml`, both workflows and the `Makefile` exist
- [ ] `packaging` merged: `plugin.spec.json` and both manifests exist
**Success Gates**:
- ⬜ `CONTRIBUTING.md` carries the four sections the release lifecycle needs: Commit messages, Integration lanes, Versioning, Branches and integration
- ⬜ `skills/umbod/scripts/umbod/docs/release.md` describes no local release command as the way to cut a release
- ⬜ `README.md` shows `claude plugin marketplace add CrackingShells/Nest` and `claude plugin install umbod@cracking-shells`, and states which ecosystems were actually verified
- ⬜ `grep -rn 'Documents/explore/async_work_style' skills/ README.md` returns nothing
**References**: [R01 §"Files"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — what each document must say; [R03 semver policy](/Users/hacker/Documents/src/CrackingShells/Umbod/skills/umbod/scripts/umbod/docs/semver-policy.md)

## Step 1: State the vocabulary, the lanes and the release lifecycle
**Goal**: Give the next author one file that answers "what type is this commit, which lane is this change, and how does it get released".
**Implementation Logic**:
Author `CONTRIBUTING.md` with the four sections: (1) Commit messages — the derived vocabulary (`feat`, `fix`, `perf`, `refactor`, `style`, `test`, `docs`, `build`, `ci`, `chore`, `revert`, `merge`, `rdm`, `report`, `design`), the mandatory scope, the 72-character subject, and that `cog check` enforces it in CI while the local hook is optional; (2) Integration lanes — released paths (`skills/**`, `plugin.json`, `.claude-plugin/**`), release-type commits (`feat` minor, `fix`/`perf`/`refactor` patch, breaking major from 1.0), and the three lanes with this repository's own rows: Reviewed PR for machinery (`ci.yml`, `pr-title.yml`, `tools/release.py`, `cog.toml`, `cliff.toml`, settings) and campaign landings, Self-merge PR for a self-contained released-path change, Direct for `__reports__/`, `__roadmap__/`, `__canons__/` and outside-the-unit docs; (3) Versioning — CI cuts every release after a merge, tag shape `v<version>`, changelog at the repository root, bump commit `chore(release): <version> [skip ci]`, nothing published to a registry; (4) Branches and integration — `milestone/<campaign>` and `task/<leaf>` for campaigns, `<type>/<topic>` for other work, merge commits only, PR title is the merge subject and PR body the merge body, pull `main` after every merge.
**Deliverables**: `CONTRIBUTING.md` — sections "Commit messages", "Integration lanes", "Versioning", "Branches and integration"
**Consistency Checks**: `grep -c '^### Commit messages\|^### Integration lanes\|^### Versioning\|^### Branches and integration' CONTRIBUTING.md | grep -qx 4` (expected: PASS)
**Commit**: `docs(contributing): state the vocabulary, lanes and release lifecycle`

## Step 2: Replace the manual runbook with the CI lifecycle
**Goal**: Stop pointing maintainers at a procedure CI has taken over, and record why the bump tool is git-cliff.
**Implementation Logic**:
Rewrite `skills/umbod/scripts/umbod/docs/release.md`: what the release job does step by step, how to verify a release by its artifacts (bump commit, tag, GitHub Release) rather than by the job log, how to recover (`workflow_dispatch` on `main`, never a stale-SHA re-run), and why the tooling is git-cliff today with release-plz taking over the crate line when the CLI is extracted and published. Keep the rationale sections that still hold and delete the manual steps, so no reader believes a local `git tag` is a release. Add a dated amendment to `semver-policy.md`: scope `skills/**` plus the plugin manifests, changelog at the root, bump commit `chore(release): <version> [skip ci]`, tag `v<version>`.
**Deliverables**: `skills/umbod/scripts/umbod/docs/release.md` — sections "What CI does", "Verifying a release", "Recovery", "Why git-cliff"; `docs/semver-policy.md` — an `Amendment (2026-12-07)` block
**Consistency Checks**: `! grep -Eq '^\s*git tag -a' skills/umbod/scripts/umbod/docs/release.md && grep -q 'workflow_dispatch' skills/umbod/scripts/umbod/docs/release.md` (expected: PASS)
**Commit**: `docs(release): replace the manual runbook with the CI lifecycle`

## Step 3: Tell installers how to install the plugin
**Goal**: A reader who has never seen the repository can install the plugin, and knows which clients were actually exercised.
**Implementation Logic**:
Add an Install section to `README.md` generated from `spawn_plugin.py install-snippet` and edited for prose: `claude plugin marketplace add CrackingShells/Nest` then `claude plugin install umbod@cracking-shells`, and the Codex equivalent. State the Rust-toolchain requirement and the build bootstrap, because the plugin ships a CLI that is built from source and not published to a registry. Extend the layout table with `plugin.json`, `.claude-plugin/plugin.json`, `plugin.spec.json`, `tools/`, `.github/workflows/`, `CONTRIBUTING.md` and `CHANGELOG.md`. Add a short release section (CI cuts releases on merge) and a license line. State plainly that Claude Code was verified end to end while Codex and Agent Plugins 1.0 clients were written to their specifications. Delete the stale note about the `async_work_style` working directory.
**Deliverables**: `README.md` — sections "Install", "Repository layout", "Releases", "License"
**Consistency Checks**: `grep -q 'umbod@cracking-shells' README.md && ! grep -q 'async_work_style' README.md` (expected: PASS)
**Commit**: `docs(readme): tell installers how to install the plugin`

## Step 4: Point the walkthrough at repository-relative paths
**Goal**: Make the manual testing walkthrough usable from any clone.
**Implementation Logic**:
Replace every absolute path in `skills/umbod/docs/testing-walkthrough.md` (`/Users/hacker/Documents/explore/async_work_style/...`) with a path relative to the repository root, and say that commands are run from the repository root. The walkthrough is the only ground-truth procedure for driving a validation cycle by hand, and a path that no clone has makes it unusable — it already points at a directory that no longer exists.
**Deliverables**: `skills/umbod/docs/testing-walkthrough.md` — every command path repository-relative
**Consistency Checks**: `! grep -q '/Users/hacker' skills/umbod/docs/testing-walkthrough.md` (expected: PASS)
**Commit**: `docs(walkthrough): point the walkthrough at repository-relative paths`
