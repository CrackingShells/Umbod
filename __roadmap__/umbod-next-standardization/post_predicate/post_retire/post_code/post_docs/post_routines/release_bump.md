# Release bump

**Goal**: Bump semver and finalize the changelog on `main` after all `--no-ff` leaf merges.
**Pre-conditions**:
- [ ] `setup_routines` merged; all prior leaves integrated to `main`
**Success Gates**:
- ⬜ semver bumped on `main` on top of the merges (not inside a feature branch) [static]
- ⬜ CHANGELOG finalized (Unreleased → new version); `umbod --version` reflects the bump [run]
**References**: [R01 §Surface 4 Release](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — bump-on-main convention

## Gotchas
Per project convention the version bump lands on `main` on top of the integration merges, NOT as a leaf commit inside a feature branch (see memory `feedback-umbod-release-bump-on-main`). Removing `umbod wake` is a breaking CLI change — choose the bump tier per the project's semver policy for breaking changes.

## Step 1: Version bump + changelog finalize
**Goal**: Cut the release commit on `main`.
**Implementation Logic**:
Bump the `version` in `scripts/umbod/Cargo.toml`; move the CHANGELOG `Unreleased` section into the new version heading with a date. Commit on `main` after the campaign's `--no-ff` merges land.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` (version), `skills/umbod/scripts/umbod/CHANGELOG.md` (release heading).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && ./target/release/umbod --version` (expected: PASS)
**Commit**: `chore(umbod-semver): bump to vX.Y.Z`
