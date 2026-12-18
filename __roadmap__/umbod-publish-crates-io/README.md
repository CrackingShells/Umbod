# umbod-publish-crates-io

## Context
Campaign root, built on `b2e4468` (`main`, release `v0.13.0`). Umbod is public at `CrackingShells/Umbod` and is installable only as a Claude Code / Codex / Agent Plugins plugin whose skills drive a Rust CLI that a user must build from the checkout. This campaign publishes the one crate, `umbod` (lib + bin, `skills/umbod/scripts/umbod`), to crates.io so `cargo install umbod --locked` is the conventional install, makes `umbod doctor` meaningful for a registry install as well as a local build, tells an agent whose plugin arrived without the binary how to install it, and teaches CI to publish each release with crates.io Trusted Publishing.

## Reference Documents
- [R01 campaign plan](~/.claude/plans/i-have-kept-umbod-delightful-platypus.md) — decisions, design A to E, verification list; mirrored in Gotchas, which is authoritative for implementers
- [R02 release lifecycle](../../skills/umbod/scripts/umbod/docs/release.md) — the pipeline this campaign extends
- [R03 CI workflow](../../.github/workflows/ci.yml) — the `gates` and `release` jobs the publish step joins
- [R04 doctor today](../../skills/umbod/scripts/umbod/src/commands/doctor.rs) — the staleness check being generalised
- [R05 former campaign](../umbod-publish-as-plugin/README.md) — this repository's campaign shape and the release machinery it built

## Goal
`cargo install umbod --locked` installs a `umbod` whose `doctor` reports its install source and, for a registry install, warns about an unreachable index or a newer release, while a local build keeps its SHA-versus-HEAD check; CI publishes every release.

## Pre-conditions
- [ ] Working tree clean on the integration branch `claude/vigilant-hellman-ccaf09`, cut from `b2e4468`; `git status --porcelain` empty
- [ ] `cargo` 1.99 plus the `1.88` toolchain (`rustup toolchain list`), `python3` 3.11+, `git`, `git-cliff` 2.13.1 and `gh` on `PATH`; `cog` and `actionlint` optional
- [ ] `https://crates.io/api/v1/crates/umbod` answers 404 (the name is free) when the campaign starts
- [ ] At least 20 GiB free on `/System/Volumes/Data` (`df -h /System/Volumes/Data`)
- [ ] The PI has not yet run any `cargo publish` for `umbod`

## Success Gates
- ✅ `make test`, `make docs`, `make check` and `make package` exit 0 on the integration branch [run]
- ✅ `cargo package --locked --list --manifest-path skills/umbod/scripts/umbod/Cargo.toml` lists no path under `tests/` or `docs/`, and `cargo +1.88 check --locked` succeeds [run]
- ✅ `tools/doctor_registry_check.sh` classifies a packaged-and-installed build as `registry`, exits 0 with the index reachable, unreachable and `--offline`, and shows `unreachable` then `skipped` [run]
- ✅ A local `cargo build --release` is classified `local`, and a commit made after the build turns it `stale` with exit 7 exactly as before the campaign [run]
- ✅ Both skills and the root README tell an agent without the binary to run `cargo install umbod --locked` and then `umbod doctor`; no instruction outside the contributor paths still tells a user to build from the checkout [static]
- ✅ In `.github/workflows/ci.yml`, `id-token: write` appears on the `publish` job only, the job cannot run for a `pull_request` event, and `python3 tools/crate_published.py serde 1.0.0` exits 0 while `python3 tools/crate_published.py umbod 99.0.0` exits 1 [run]
- ✅ The PI sanctioned the install docs before the publish pipeline merged, and walked the one-time bootstrap with the coordinator [static]
- ✅ Every README and leaf in this campaign passes `dirtree-rdm validate`, and every Nodes table maps 1:1 onto its filesystem entries [run]

## Gotchas
**LOCKED DECISIONS (decided with the PI 2026-12-18; report a defect rather than redesign).**
Publish only `umbod`; no workspace split, no `umbod-core`. Authentication is crates.io Trusted Publishing (GitHub OIDC) behind a GitHub environment named `crates-io`; no long-lived token ever enters a repository secret. `umbod doctor` queries crates.io by default; an unreachable index or a newer release is a warning with exit 0; `--offline` and an environment variable skip the query. Crate and plugin share one version and the one tag `v<version>`. The PI sanctions the install docs before anything that can publish lands.
**Ownership graph (every invalidated artifact has exactly one owner).** `Cargo.toml` metadata and `include`: `package_the_crate`; `Cargo.toml` dependencies and `Cargo.lock`: `install_aware_doctor` (it runs after `package_the_crate`, so the two never write the file together); `Makefile` target `package`: `package_the_crate`; `build.rs`, `src/commands/doctor.rs`, `src/cli.rs`, `src/main.rs`, `tests/cmd_doctor.rs`, the `doctor` section of `docs/cli.md`, `tools/doctor_registry_check.sh`: `install_aware_doctor`; root `README.md` (every section except Releases), `CONTRIBUTING.md`, both `SKILL.md`, `skills/umbod-setup/references/preflight.md`, `skills/umbod-setup/evals/evals.json`, `skills/umbod/docs/testing-walkthrough.md`, crate `README.md` link text: `install_docs`; `.github/workflows/ci.yml`, `tools/crate_published.py`, `docs/release.md`, the Releases section of the root `README.md`, the module docstring of `tools/release.py`: `ci_trusted_publish`. A leaf that needs a file it does not own reports it; it does not edit it.
**Bootstrap window and the `PUBLISH_CRATE` switch.** crates.io lets a Trusted Publisher be configured only for a crate that already exists, so the PI publishes the first version by hand. Until then the `publish` job must be a clean no-op, not a red run: it is guarded by the repository variable `PUBLISH_CRATE == 'true'`, which the PI sets in the last bootstrap step. Claude never runs `cargo publish`, never reads a token, and never sets that variable.
**Environment contract (measured, not assumed).** Run every cargo command with `--manifest-path <worktree>/skills/umbod/scripts/umbod/Cargo.toml` and `CARGO_TARGET_DIR=/private/tmp/claude-501/s/297825503736/scratchpad/target`, one shared target directory, never one per agent. A build in one worktree is a different package id from the same crate in another worktree, so the shared directory never serves one worktree another's code. The baseline test log of the untouched crate is `/private/tmp/claude-501/s/297825503736/scratchpad/baseline_test.log`. Read pass and fail from the exit status and the `test result:` lines. A `~/.cargo/bin/umbod` exists on this machine and is the PI's own binary: nothing in this campaign may run `cargo install` without `--root <scratch dir>`, and nothing may touch `~/.cargo`.
**Frugality.** Delete scratch `--root` directories, unpacked `.crate` files and any worktree you created as soon as the leaf's gates have passed. Check `df -h /System/Volumes/Data` before a build that is not already cached. Record what you created in the leaf's Progress notes so cleanup can find it.
**Verification by risk.** `install_aware_doctor` and `ci_trusted_publish` each get an adversarial verifier subagent (Claude Sonnet 5, read-only) before merge; `package_the_crate` and `install_docs` merge on the implementer's report plus the coordinator's integration review. The install docs additionally wait for the PI's sanction.
**Commit vocabulary.** `cliff.toml` bumps on `feat`, `fix`, `perf`, `refactor`; `build`, `docs`, `ci`, `test`, `chore`, `rdm`, `report`, `design` and `merge` do not bump. Scopes are free: this campaign uses `crate`, `doctor`, `skills`, `release`. A `feat(doctor)` merged to `main` cuts `v0.14.0`, the first version the PI publishes.

## Status
```mermaid
graph TD
    package_the_crate[Package the crate for crates.io]:::planned
    doctor[Install-aware doctor]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `package_the_crate.md` | 📄 Leaf Task | ⬜ Planned |
| `doctor/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
