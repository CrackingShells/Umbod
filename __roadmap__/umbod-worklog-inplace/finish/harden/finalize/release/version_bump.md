# cliff flip + 0.7.0 + CHANGELOG

**Goal**: Retire the semver footgun, bump umbod to 0.7.0, and regenerate the changelog — landed on `main` after the campaign's `--no-ff` merges.
**Pre-conditions**:
- [ ] All prior leaves merged into `main` via `--no-ff` (feature complete on main)
- [ ] Run from `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ `cliff.toml` has `breaking_always_bump_major = false`
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` yields `v0.7.0`
- ⬜ `Cargo.toml` version `0.7.0`; `Cargo.lock` in sync; `CHANGELOG.md` regenerated with a BREAKING CHANGES entry for the `--worklog` removal
**References**: [plan Release section](../../../../../../../.claude/plans/abundant-riding-squid.md) — release runbook + version trap

## Step 1: Flip cliff bump policy
**Goal**: Stop forcing a major bump on pre-1.0 breaking changes.
**Implementation Logic**:
In `skills/umbod/scripts/umbod/cliff.toml`, set `breaking_always_bump_major = false` (leave `features_always_bump_minor = true`).
This makes a `feat!`/`BREAKING CHANGE` commit bump the minor pre-1.0, so the honestly-marked `--worklog` removal yields 0.7.0 rather than 1.0.0 — and no one has to remember the "commit-breaking-as-plain-feat" trick again.
**Deliverables**: `skills/umbod/scripts/umbod/cliff.toml` (`breaking_always_bump_major = false`).
**Consistency Checks**: `test "$(git cliff --bumped-version --include-path 'skills/umbod/**')" = v0.7.0` (expected: PASS)
**Commit**: `chore(umbod-semver): stop forcing a major bump on pre-1.0 breaking changes`

## Step 2: Bump to 0.7.0 and regenerate the changelog
**Goal**: Land the version + changelog on main.
**Implementation Logic**:
Follow `docs/release.md`: set `Cargo.toml` version to `0.7.0`; sync `Cargo.lock` (`cargo build`); regenerate `CHANGELOG.md` via `git cliff --include-path "skills/umbod/**"` with a `## [0.7.0]` entry whose BREAKING CHANGES prose documents the `--worklog` removal and the in-place WORKLOG model.
This commit lands on `main` on top of the completed `--no-ff` merges (bump-on-top house rule), not inside a feature branch.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` (version 0.7.0), `skills/umbod/scripts/umbod/Cargo.lock` (synced), `skills/umbod/scripts/umbod/CHANGELOG.md` (`## [0.7.0]` entry).
**Consistency Checks**: `grep -q '^version = "0.7.0"' Cargo.toml && cargo build` (expected: PASS)
**Commit**: `chore(umbod-release): v0.7.0`
