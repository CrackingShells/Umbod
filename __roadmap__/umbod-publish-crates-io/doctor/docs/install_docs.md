# Install docs and the missing-binary path

**Goal**: Every page that tells a person or an agent how to install umbod leads with `cargo install umbod --locked`, an agent whose plugin arrived without the binary can recover alone, and contributors keep a clear local-build path.
**Pre-conditions**:
- [ ] `install_aware_doctor` merged: `umbod doctor --help` shows the offline flag and `docs/cli.md` describes the install source
- [ ] A grep inventory of every instruction to build from the checkout exists in the leaf's Progress notes before the first edit
**Success Gates**:
- ⬜ `grep -c 'cargo install umbod --locked' README.md skills/umbod/SKILL.md skills/umbod-setup/SKILL.md skills/umbod-setup/references/preflight.md CONTRIBUTING.md` reports a non-zero count for each of the five files [static]
- ⬜ `grep -rn 'cargo build --release\|cargo install --path\|target/release' README.md skills CONTRIBUTING.md --include='*.md' --include='*.json'` returns only lines under a contributor or local-build heading, or lines that say they are the contributor path [static]
- ⬜ `python3 tools/check_plugin.py --root . --spec plugin.spec.json` and `make check` exit 0 [run]
- ⬜ `make docs` and `make test` exit 0 [run]
- ⬜ The PI read the diff and sanctioned it in chat [static]
**References**: [R01 §E](~/.claude/plans/i-have-kept-umbod-delightful-platypus.md) — what each file says; [R05 preflight](../../../skills/umbod-setup/references/preflight.md) — today's A0 procedure

## Step 1: Refactor the root README around the registry install
**Goal**: A reader meets the shortest working install first and the contributor path second.
**Implementation Logic**:
Restructure the root `README.md` `Install` and `Requirements` sections only. Order: (1) the binary: `cargo install umbod --locked`, then `umbod doctor`, with one sentence on what a healthy and a warned `doctor` look like (a warning about an update is advisory and exits 0); (2) the plugin for Claude Code, Codex and Agent Plugins clients, as today; (3) a short `Building from source (contributors)` subsection holding the existing `cargo build --release --manifest-path ...` lines and the sentence that `doctor` then reports a `local` build and compares it with the checkout. Keep `What was verified`, the layout table and the name section as they are. Do not edit the `Releases` section: `ci_trusted_publish` owns it. Update the layout table row for `skills/umbod/scripts/umbod/` to say the crate is published as `umbod`.
**Deliverables**: `README.md` — sections `Install`, `Requirements`, `Building from source (contributors)`
**Consistency Checks**: `grep -q 'cargo install umbod --locked' README.md && grep -q 'Building from source' README.md` (expected: PASS)
**Commit**: `docs(readme): lead the install with cargo install umbod`

## Step 2: Tell both skills what to do when the binary is missing
**Goal**: A plugin added to an agent system without the binary is recoverable by the agent without improvising a cycle.
**Implementation Logic**:
In `skills/umbod/SKILL.md`, replace the build-from-source sentence near line 73 with a short `Binary missing? Install it` section; in `skills/umbod-setup/SKILL.md` add the same section (same words, so the two cannot drift; the second may link the first). Content: `which umbod` exiting non-zero means the binary is absent; run `cargo install umbod --locked`; if `cargo` is missing, stop and escalate to the user (do not start a cycle, as the skill already says); run `umbod doctor` and require exit 0; compare `umbod --version` with the plugin's version in `.claude-plugin/plugin.json` and, when the binary is older, run the same install command (it upgrades); contributors testing a WIP checkout use the contributor path of the README instead. Keep both skills inside whatever size limits `tools/check_plugin.py` enforces; run it.
**Deliverables**: `skills/umbod/SKILL.md` — section `Binary missing? Install it`; `skills/umbod-setup/SKILL.md` — the same section
**Consistency Checks**: `grep -c 'Binary missing? Install it' skills/umbod/SKILL.md skills/umbod-setup/SKILL.md` (expected: PASS); `python3 tools/check_plugin.py --root . --spec plugin.spec.json` (expected: PASS)
**Commit**: `docs(skills): say how to install the binary when it is missing`

## Step 3: Rewrite the preflight A0 procedure for both install sources
**Goal**: The setup skill's first action handles a registry install and a local build and quotes the real doctor output.
**Implementation Logic**:
Rewrite `skills/umbod-setup/references/preflight.md` A0. Step 1 (`which umbod`): absent means `cargo install umbod --locked`; the build-from-source block moves to a `Contributor path` paragraph. Step 2 (`umbod doctor`) now explains, per install source, what an exit 0 and each line mean: `registry` (no staleness check; an `Update` warning with the printed `cargo install umbod --locked` is advisory; `unreachable` means the index could not be reached and is not a failure; `--offline` or `UMBOD_OFFLINE` skips the query), `local` (the SHA check: stale exits 7 and the hint names both commands), `unknown`. Replace the example block that shows `CHECK staleness: STALE` with output taken from running the new binary, not invented. Update row 2 of the five-point checklist and `skills/umbod-setup/evals/evals.json` wherever an eval asserts the old build instruction. Update the table of contents at the top.
**Deliverables**: `skills/umbod-setup/references/preflight.md` — A0 steps 1 and 2, `Contributor path`; `skills/umbod-setup/evals/evals.json` — assertions that mention a build command
**Consistency Checks**: `python3 -c "import json; json.load(open('skills/umbod-setup/evals/evals.json'))"` (expected: PASS); `grep -q 'registry' skills/umbod-setup/references/preflight.md` (expected: PASS)
**Commit**: `docs(skills): rewrite the preflight doctor step for both installs`

## Step 4: Close the contributor path and sweep what is left
**Goal**: No instruction outside the contributor path still sends a user to build from the checkout, and contributors know what `doctor` tells them.
**Implementation Logic**:
In `CONTRIBUTING.md` add or revise a `Local builds` section: build with `cargo build --release --manifest-path ...`, put `target/release` first on `PATH` (and say that this shadows a registry install, which `doctor` reports as `shadowed-by`), what `doctor` prints for a local build (SHA versus HEAD, the dirty warning, stale exits 7), how to return to the published release (`cargo install umbod --locked`), and that `make test`, `make docs`, `make check` and `make package` are the gates. Then sweep: `skills/umbod/docs/testing-walkthrough.md` (rebuild instructions stay but are labelled contributor), the crate README links if a path moved, and every other hit of the inventory in this leaf's Progress notes; change a hit only if it is an install instruction for users. The `tests/e2e/*.sh` scripts build from the checkout by design and are not touched.
**Deliverables**: `CONTRIBUTING.md` — section `Local builds`; `skills/umbod/docs/testing-walkthrough.md` — contributor labelling
**Consistency Checks**: `grep -q 'cargo install umbod --locked' CONTRIBUTING.md && grep -q 'shadowed' CONTRIBUTING.md` (expected: PASS); `make check` (expected: PASS)
**Commit**: `docs(contributing): document the local build next to the registry install`
