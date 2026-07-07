# Version bump, CHANGELOG, wake observation report + reminder

**Goal**: Ship v0.5.2 metadata and capture the deferred `wake` follow-up.
**Pre-conditions**:
- [ ] N1 + N2 integrated on-branch; full `cargo test` green.
**Success Gates**:
- ⬜ [static] `Cargo.toml` version `== 0.5.2`; `CHANGELOG.md` contains `## [0.5.2]` with a `### Bug Fixes` entry naming both defects.
- ⬜ [run] `cargo build --release` succeeds; `umbod doctor` reports not-stale against new HEAD.
- ⬜ [static] `__reports__/umbod-cli/NN-observation_v0.md` (wake follow-up) exists.
- ⬜ [behavioral] macOS reminder present on the **Umbod** list (verify via Reminders MCP search).
**References**: plan §"Out of scope"/§"Version bump & commits" (`~/.claude/plans/load-the-mac-os-quiet-lynx.md`); `writing-reports` skill (observation type) + existing `__reports__/umbod-cli/00-observation_v0.md` naming; semver precedent commit `7d8a741`

## Step 1: Version bump + CHANGELOG
**Goal**: Record the release.
**Implementation Logic**:
Bump `skills/umbod/scripts/umbod/Cargo.toml` `0.5.1 → 0.5.2`. Add a `## [0.5.2] - <date>` section to `CHANGELOG.md` with a `### Bug Fixes` entry summarizing Bug #1 (durable begin-cycle flip) and Bug #2 (validate-before-write + pre-tag orphan reclaim). `cargo build --release` to refresh the binary provenance.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` (version `0.5.2`); `skills/umbod/scripts/umbod/CHANGELOG.md` (`## [0.5.2]` section).
**Consistency Checks**: `grep '^version = "0.5.2"' skills/umbod/scripts/umbod/Cargo.toml && grep -q '## \[0.5.2\]' skills/umbod/scripts/umbod/CHANGELOG.md && (cd skills/umbod/scripts/umbod && cargo build --release)` (expected: PASS)
**Commit**: `chore(umbod-semver): bump to v0.5.2`

## Step 2: wake observation report + tracking reminder
**Goal**: Hand off the deferred `wake` fragility to a future agent, and track it outside the repo.
**Implementation Logic**:
Via `writing-reports` (type `observation`), write `__reports__/umbod-cli/NN-observation_v0.md` (next free NN). Cover: `wake.rs` auto-flip persists STATUS uncommitted (module doc lines 7-8), why it is the same invariant violation as Bug #1, the broader blast radius (many topics, PI branch), and the suggested fix (reuse `commit_status_flip`). Model-first, no code dumps. Then create a macOS reminder on the **Umbod** list via the Reminders MCP tool (title "wake auto-flip writes STATUS uncommitted (same class as begin-cycle flip)", priority normal, tag `#est60m`, notes pointing at the report path and noting it was deferred out of v0.5.2). The reminder is not a repo artifact; only the report is committed.
**Deliverables**: `__reports__/umbod-cli/NN-observation_v0.md`; one macOS reminder on the Umbod list.
**Consistency Checks**: `ls __reports__/umbod-cli/*observation*` (expected: PASS)
**Commit**: `docs(umbod-cli): observation report on wake uncommitted-flip follow-up`
