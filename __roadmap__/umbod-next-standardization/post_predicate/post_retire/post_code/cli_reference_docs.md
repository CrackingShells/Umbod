# CLI reference docs

**Goal**: Rewrite the CLI reference — remove the `wake` section, document the `next → begin-cycle` path — and add a CHANGELOG entry.
**Pre-conditions**:
- [ ] Code leaves merged. Runs in parallel with `skill_flow_docs` and `test_realignment`.
**Success Gates**:
- ⬜ `docs/cli.md` has no `wake` command section; documents `next` and `begin-cycle` as the operational path [static]
- ⬜ every `umbod <verb>` documented in `docs/cli.md` passes `umbod <verb> --help` (exit 0) [run]
- ⬜ `CHANGELOG.md` has an entry noting the breaking `wake` removal [static]
**References**: [R01 §Surface 2 (CLI reference)](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — cli.md anchors

## Step 1: Rewrite cli.md + CHANGELOG
**Goal**: The CLI reference matches the shipped verb surface.
**Implementation Logic**:
In `scripts/umbod/docs/cli.md`: remove the dedicated `wake` section (`:821-858`); document the `next → begin-cycle` operational path; fix cross-references and the blocked-derivation note (`:206-242,1106-1120,1200`). Add a `scripts/umbod/CHANGELOG.md` entry under Unreleased describing the breaking removal of `umbod wake` and the move to `umbod next`.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md`, `skills/umbod/scripts/umbod/CHANGELOG.md`.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && ! grep -q '### `umbod wake`' docs/cli.md && cargo build --release && for v in next begin-cycle diff status show; do ./target/release/umbod $v --help >/dev/null || exit 1; done` (expected: PASS)
**Commit**: `docs(umbod-cli): remove wake, document next → begin-cycle path`
