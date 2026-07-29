# v0.7.1 bump and changelog

**Goal**: Cut v0.7.1 on `main`, on top of the campaign's `--no-ff` merges.
**Pre-conditions**:
- [ ] All prior leaves merged into `main` via `--no-ff` (feature complete on main)
- [ ] `cargo test` green on `main`
- [ ] Run from `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` yields `v0.7.1`
- ⬜ `Cargo.toml` version `0.7.1`; `Cargo.lock` in sync; `CHANGELOG.md` carries a `## [0.7.1]` entry naming the HEAD-realignment fix
- ⬜ Annotated tag `v0.7.1` on the bump commit
**References**: [release runbook](../../../../../skills/umbod/scripts/umbod/docs/release.md) — the manual git-cliff procedure; [semver policy](../../../../../skills/umbod/scripts/umbod/docs/semver-policy.md) — why this is a patch

## Step 1: Bump to 0.7.1 and regenerate the changelog
**Goal**: Land the version and changelog on `main`.
**Implementation Logic**:
The campaign's behaviour change is committed as `fix(umbod-finish-cycle):` inside `skills/umbod/**`, which `cliff.toml`'s parsers map to Bug Fixes and `docs/semver-policy.md:14-15` maps to a patch bump — so the computed next version is `v0.7.1`. Verify that with `git cliff --bumped-version --include-path "skills/umbod/**"` before touching anything; if it reports something other than `v0.7.1`, stop and report rather than forcing the version, because a mismatch means a commit type in the campaign was not what the roadmap assumed.

Then follow `docs/release.md`: regenerate `CHANGELOG.md` with `git cliff --tag "$NEXT" --output CHANGELOG.md --include-path "skills/umbod/**"`, set `Cargo.toml`'s version to `0.7.1`, sync `Cargo.lock` with `cargo build`, commit, and plant the annotated tag. Entries are shaped `- *(<scope>)* <Sentence-case description>` under `### Bug Fixes`, matching the `## [0.7.0]` entry above it.

This commit lands on `main` on top of the completed `--no-ff` merges — the bump-on-top house rule — never as a leaf commit inside a feature branch. Do not run `cargo install` from this worktree: `docs/release.md` warns that installing from a temporary worktree leaves `umbod doctor` reporting a stale build; that step belongs to the canonical checkout.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` (version `0.7.1`), `skills/umbod/scripts/umbod/Cargo.lock` (synced), `skills/umbod/scripts/umbod/CHANGELOG.md` (`## [0.7.1]` entry under `### Bug Fixes`), annotated tag `v0.7.1`.
**Consistency Checks**: `grep -q '^version = "0.7.1"' Cargo.toml && cargo build` (expected: PASS)
**Commit**: `chore(umbod-semver): bump to v0.7.1`
