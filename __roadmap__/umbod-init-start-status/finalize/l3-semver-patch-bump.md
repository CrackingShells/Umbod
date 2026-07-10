# Semver patch bump to 0.5.3

**Goal**: Bump the umbod crate to v0.5.3 and record the init start-state change in the changelog, so the released version reflects the landed refactor.
**Pre-conditions**:
- [ ] L1 and L2 both `done` and integrated onto the campaign HEAD (runs after the depth-0 level).
- [ ] Task branch off the integrated HEAD (so the bump sits atop the landed code + docs).
**Success Gates**:
- ⬜ [static] `Cargo.toml` version == `0.5.3`.
- ⬜ [static] `CHANGELOG.md` has a `## [0.5.3] - 2026-07-10` entry describing the needs-pi-review init start state.
- ⬜ [run] `cargo build --release` succeeds.
**References**: `scripts/umbod/Cargo.toml:3` (`version = "0.5.2"`); `scripts/umbod/CHANGELOG.md` (latest `## [0.5.2] - 2026-07-07`); prior bump precedent `chore(umbod-semver): bump to v0.5.2`.

## Step 1: Bump version + changelog
**Goal**: Cap the refactor with a patch release.
**Implementation Logic**:
In `scripts/umbod/Cargo.toml`, change `version = "0.5.2"` → `version = "0.5.3"`. In `scripts/umbod/CHANGELOG.md`, add a new `## [0.5.3] - 2026-07-10` section above `## [0.5.2]`, matching the existing entry format, with a one-line note that `umbod init` now scaffolds new topics in `needs-pi-review` (was `active`) so they await a PI signal before wake pickup. Do not edit older changelog entries.
**Deliverables**: `scripts/umbod/Cargo.toml` (version `0.5.3`); `scripts/umbod/CHANGELOG.md` (new `## [0.5.3]` section).
**Consistency Checks**: `grep -nE '^version = \"0.5.3\"' scripts/umbod/Cargo.toml && grep -n '0.5.3' scripts/umbod/CHANGELOG.md && (cd scripts/umbod && cargo build --release)` (expected: PASS)
**Commit**: `chore(umbod-semver): bump to v0.5.3`
