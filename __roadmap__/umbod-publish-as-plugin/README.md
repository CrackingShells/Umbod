# umbod-publish-as-plugin

## Context
Campaign root, built on `de6664a` (`main`, tag `v0.12.0`). Umbod has been local-only until now: no
remote, no CI, no LICENSE, no CONTRIBUTING, and a release process that is a manual runbook
(`skills/umbod/scripts/umbod/docs/release.md`). It already carries 552 skill-touching commits, 25
tags (`v0.1.0`…`v0.12.0`), a working git-cliff bump policy, and two agent skills. This campaign
publishes it: a GitHub remote at `CrackingShells/Umbod`, history and releases compliant with
`writing-history` and `writing-release`, the repository packaged as a hub-mode plugin for Claude
Code, Codex and Agent Plugins 1.0 clients, and the plugin listed in `CrackingShells/Nest`.

## Reference Documents
- [R01 campaign plan](~/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — decisions, file inventory, delegation table; mirrored in Gotchas, which is authoritative for implementers
- [R02 release runbook](../../skills/umbod/scripts/umbod/docs/release.md) — the manual procedure this campaign replaces with CI
- [R03 semver policy](../../skills/umbod/scripts/umbod/docs/semver-policy.md) — the bump mapping and its two amendments
- [R04 former campaign](../umbod-short-flags/README.md) — this repository's campaign shape, gates and Gotchas style

## Goal
Umbod is published at `CrackingShells/Umbod`, released by CI on every merge to `main`, and installable as `umbod@cracking-shells` from Nest.

## Pre-conditions
- [ ] Working tree clean on `main` at `de6664a`; `git status --porcelain` empty
- [ ] `git-cliff` 2.13.1, `cargo` 1.99, `gh`, `claude`, `python3` on `PATH`; `cog` installed or absent (the commit-msg hook fails open, CI checks ranges instead)
- [ ] The active `gh` token carries the `workflow` scope — otherwise stop and ask the PI before any push of `.github/workflows/**`
- [ ] `CrackingShells/Umbod` does not exist yet (`gh repo view CrackingShells/Umbod` fails)
- [ ] `CrackingShells/Nest` is cloneable and its marketplace name is `cracking-shells`, owned by Nest alone

## Success Gates
- ✅ `git ls-remote origin` shows `main` and every tag up to `v0.12.0`, and no topic branch [run]
- ✅ `git ls-remote origin` shows tag `v0.13.0` [run]
- ✅ `python3 tools/check_plugin.py --root . --spec plugin.spec.json` exits 0 and `claude plugin validate .claude-plugin/plugin.json` passes [run]
- ✅ `tools/plugin_install_check.sh` installs the plugin from a scratch marketplace and `claude plugin list` shows it [run]
- ✅ The campaign PR's gates, commit-range check and PR-title check were green before the PI merged it as `72b9f35` [run]
- ✅ The release job produced bump commit `d60725e chore(release): 0.13.0 [skip ci]`, annotated tag `v0.13.0`, and a GitHub Release; `plugin.json` version = `Cargo.toml` version = tag [static]
- ✅ `CHANGELOG.md` at the repository root contains the `0.13.0` section [static]
- ✅ A second `workflow_dispatch` run of the release job reports nothing to release [run]
- ✅ `umbod` is listed in both Nest catalogues (`.claude-plugin/marketplace.json` and `.agents/plugins/marketplace.json`) in the same order, with a matching README row — CrackingShells/Nest#1 merged as `7ddd837` [static]
- ✅ `claude plugin marketplace update cracking-shells && claude plugin install umbod@cracking-shells` succeeds and both bundled skills resolve from the plugin cache [run]
- ✅ No `umbod*` entry remains under `~/.claude/skills` and nothing else there was touched — the two symlinks were already absent when the step ran; the plugin cache is the only copy [static]
- ✅ `make hooks` installs the commit-msg hook and a subject without a scope is rejected [run]
- ✅ No worktree registered by another repository was inspected or removed [static]
- ✅ Every README and leaf in this campaign passes `dirtree-rdm validate`, and every directory's Nodes table maps 1:1 onto its filesystem entries [run]

## Gotchas
**LOCKED DECISIONS (decided with the PI 2026-12-07; report a defect rather than redesign).**
License: `AGPL-3.0-or-later` (matches Pinion, Plumage, colgrep-mcp) in `LICENSE`, `Cargo.toml` and
every manifest. Release scope: the whole of `skills/umbod/**` (crate **and** `SKILL.md`,
`references/**`, `docs/**`), widened to `skills/**` because the plugin ships `umbod-setup` too;
`CHANGELOG.md` moves to the repository root. Commit checker: **cocogitto 7.0.0** (the org's Rust
precedent, `Candler/cog.toml` and `Candler/.github/workflows/pr-title.yml`), never commitizen or
commitlint. Bump tool: **git-cliff** behind a unit descriptor in `tools/release.py` — release-plz
cannot see a `SKILL.md`-only change (a package changes only when files under the package directory
change), and a version that does not move means Codex silently never reinstalls. release-plz takes
over the crate line, as Candler configures it, when the CLI leaves the skill and is published
(`umbod-v*` tags); the plugin keeps the git-cliff skill line (`v*` tags). `main` is **unprotected**
with merge-commit-only settings; the Direct lane stays real for `__reports__/`, `__roadmap__/`,
`__canons__/`, `README.md`, `CONTRIBUTING.md`. One plugin, `umbod`, with `skills: "./skills/"`.
Hub mode: no local marketplace file is ever written — Nest owns `cracking-shells`.
**WHAT MUST BE TRACKED (it must travel into every worktree).** `cog.toml` (the commit-msg hook script
lives inside it), `cliff.toml`, `plugin.spec.json`, `plugin.json`, `.claude-plugin/plugin.json`,
`tools/**`, `.github/workflows/**`, `Makefile`, `CONTRIBUTING.md`, `LICENSE`, `CHANGELOG.md`, and
this roadmap. `.gitignore` gains only `.claude/worktrees/`, `.claire/worktrees/`, `dist/` — a
directory-level `.claude/` rule would hide committed agent config from fresh worktrees. Nothing here
uses Node; `node_modules/` is not ignored because it never exists. `cog install-hook` writes into
the common git dir, so one install serves every linked worktree; CI installs nothing and checks the
commit range instead.
**WORKTREES.** Only worktrees registered by **this** repository may be pruned, and only after
`git worktree list` plus `git -C <path> status --porcelain` prove they belong here and are clean.
Anything dirty is reported and left in place. A worktree registered by another repository is never
inspected or removed.
**DELEGATION (see the campaign plan's table; changes need the PI).** `Agentic-Medium` (`low`) takes
`packaging`, `release_scope`, `local_verification` step 1 and `nest_listing` steps 1–2;
`Reasoning-Medium` (`low`) drafts `policy_docs`; `Reasoning-Large` (`max`) is the read-only
adversarial verifier. In-house: `release_pipeline`, `landing`, `housekeeping`, `remote_bootstrap`,
`nest_listing` step 3, `install_and_uninstall`. A delegated PASS is a claim, not evidence — the
orchestrator re-runs every gate before merging. No token ever enters a subagent prompt.
**DEVIATION (2026-12-08).** With one contributor and one campaign PR, each leaf's commits went directly on `milestone/umbod-publish-as-plugin` instead of a `task/<leaf>` branch: a per-leaf branch would be rebased and merged only to land in the same pull request, adding merge records nobody reads. The campaign's merge commit remains the unit boundary. Per-leaf branches return as soon as a leaf needs independent review.
**BRANCHES AND INTEGRATION.** `milestone/umbod-publish-as-plugin` off `main` once
`remote_bootstrap` has pushed; each leaf on `task/<leaf-name>` off the milestone tip; integrate
rebase → re-verify → `git merge --no-ff` with `merge(<leaf>): <what lands>`. Exception:
`remote_bootstrap` runs on `main` (it creates the remote; its only commit is roadmap bookkeeping on
a non-released path). The milestone branch is the campaign's single PR, titled
`merge(plugin): publish umbod to the CrackingShells marketplace`, self-merged on green; a refused
self-merge is handed to the PI, never worked around.
**COMMITS.** Vocabulary: `feat`, `fix`, `perf`, `refactor`, `style`, `test`, `docs`, `build`, `ci`,
`chore`, `revert`, `merge`, `rdm`, `report`, `design`. Scope is mandatory and names the topic.
Roadmap bookkeeping uses `rdm(umbod-publish-as-plugin): …`. Trailer:
`Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>`.
**VERSIONING.** First CI release is `0.13.0`, cut by the `feat(plugin)` commit. No leaf bumps the
version by hand; `tools/release.py` moves `Cargo.toml`, `Cargo.lock`, `plugin.json` and
`.claude-plugin/plugin.json` together.
**FORMATTING.** The crate is not `cargo fmt`-clean (~120 files differ under rustfmt 1.99) and
`cargo clippy -D warnings` reports 3 findings. Neither is a gate in this campaign; never reformat a
file you do not otherwise touch.
**CLOSED (2026-12-08).** Every node is `done`. The repository is published, released by CI at `v0.13.0`, listed in Nest and installable as `umbod@cracking-shells`. Open follow-ups live in the PR bodies and the campaign plan: `cargo fmt`/clippy cleanup, a `SessionStart` staleness hook, and release-plz taking over the crate line when the CLI is extracted and published.

## Status
```mermaid
graph TD
    housekeeping[Housekeeping]:::done
    remote_bootstrap[Remote Bootstrap]:::done
    packaging[Packaging]:::done
    release_scope[Release Scope]:::done
    rollout[Rollout]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `housekeeping.md` | 📄 Leaf Task | ✅ Done |
| `remote_bootstrap.md` | 📄 Leaf Task | ✅ Done |
| `packaging.md` | 📄 Leaf Task | ✅ Done |
| `release_scope.md` | 📄 Leaf Task | ✅ Done |
| `rollout/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `housekeeping.md` | --- | 2 | `a035ce9` ignores worktree copies and build output; 3 dead worktrees removed (agent-a67c89de584b594b5, agent-aa681af6e4161a8f4, nifty-herschel-932ebb), 81 merged branches deleted, the 2 unmerged kept. Preserved and reported: `.claude/worktrees/sleepy-visvesvaraya-64176d` (3 untracked reports plus an unmerged branch; its broken registration was pruned, its files were not touched), the two external registrations under `~/Documents/tmp/claude-worktrees/async_work_style`, and `.claire/` (its removal was not authorized) |
| `packaging.md` | --- | 4 | `147bc06` AGPL-3.0 license, `cffb7ec` hub-mode spec, `82564cf` generated manifests (the release-type commit), `ae0a6a6` vendored checker plus its `spawn_plugin` sibling; `check_plugin.py --spec` clean |
| `release_scope.md` | --- | 2 | `3bccb0e` moved `cliff.toml` to the root, `d10c4d6` regenerated `CHANGELOG.md` there without `--tag` (pinning it re-dated the last release); four dropped sections recovered, no entry lost, second run identical |
| `release_pipeline.md` | --- | 6 | `6c40953` `tools/release.py` (dry run `next v0.13.0`, full `--no-push` run proved in a scratch clone: bump commit, five files, annotated tag, then `nothing to release`), `d71296b` `cog.toml` (hook exercised: good rc=0, no-scope rc=1, 84-char rc=1, fixup rc=0; `cog check main..HEAD` clean), `aadbb2e` `ci.yml`, `782d360` `pr-title.yml` (title shape and length simulated), `c0974bb` `Makefile` (`make check`, `make hooks` run) |
| `policy_docs.md` | --- | 4 | `bca6b40` `CONTRIBUTING.md` (four lifecycle sections), `7d5a28d` CI release lifecycle plus the semver-policy amendment, `925fdd2` README install/layout/release/license, `dd36d90` walkthrough made relative; `make check` warns only about the README install line, which this leaf added |
| `local_verification.md` | --- | 6 | `52ea5b5` scratch-marketplace install check (first run exposed a source path climbing out of the marketplace), `d573b52` bytecode untracked, `8168110` tag recovery plus four loud-failure guards, `73452ea` document claims corrected; independent verifier (`Reasoning-Large`, max) returned 3 CONFIRMED + 3 MINOR + 2 NOTE, all fixed: missing-tag deadlock (recovery replayed in a clone: `0.13.0 is already committed; completing the missing tag`), false README sandbox claim, silent Cargo no-op, lock double-entry, `--no-push` branch bypass, local-release wording. Gates on the fixed head: cargo test, regen_docs, check_plugin, plugin validate, install check, cog check, release dry run all pass |
| `remote_bootstrap.md` | --- | 1 | Repository created at https://github.com/CrackingShells/Umbod (public), `main` pushed at `9add558`, all 25 tags pushed, topics set, settings read back `true,false,false,PR_TITLE,PR_BODY,true`; deviation: created without `--source --push` because `--push` would have published the current branch as the default, so `origin` was added and `main` pushed explicitly |
| `landing.md` | `milestone/umbod-publish-as-plugin` | 2 | Steps 1–2 done: branch pushed, PR https://github.com/CrackingShells/Umbod/pull/1 opened with the campaign title and body; checks on head `d160955` green (Changed paths, Commit messages, Gates 3m26s, Pull request title; Release correctly skipped on a pull request). Step 3 BLOCKED: `gh pr merge 1 --merge` was refused twice by the execution policy ("merge authorized only on green; CI status unverified", then "same PR merge refused earlier; no later human grant"); per the self-merge fallback the green pull request is handed to the PI and nothing was retried or worked around. Steps 4 onward follow the PI's merge |
| `landing.md` | --- | 0 | PI merged PR #1 as `72b9f35`; release run 48028145212 produced `d60725e`, `v0.13.0` and its Release; dispatch run 48028957237 printed `nothing to release`; two workflow annotations recorded as follow-ups |
| `nest_listing.md` | feat/add-umbod | 2 | CrackingShells/Nest#1 (`f36c716` entries, `8c0c8d1` README row), `claude plugin validate .` passes; the `url`-shaped entry was proven by installing `umbod` at `0.13.0` from a throwaway marketplace with both skills resolving from the cache |
| `install_and_uninstall.md` | --- | 0 | Blocked: Nest#1 unmerged, so `cracking-shells` does not yet list `umbod`. Install path already proven with the same `url` entry at `0.13.0`; the two dangling symlinks are left in place until then |
| `ci/fix-workflow-inputs` | ci/fix-workflow-inputs | 2 | Follow-up PR #2 (`06cdd56` dead `toolchain:` input and `actions/checkout` v7, `62e6c91` probe cache cleanup): green on Changed paths, Commit messages, Gates 2m7s and the title check; merge left to the PI |
| `install_and_uninstall.md` | --- | 0 | Nest#1 merged `7ddd837`; marketplace updated, `umbod@cracking-shells` installed at `0.13.0` (user scope, enabled), `claude plugin details` lists both skills, both resolve from the plugin cache. The two `~/.claude/skills/umbod*` symlinks were already absent — not removed here; the rest of that directory is unchanged |
