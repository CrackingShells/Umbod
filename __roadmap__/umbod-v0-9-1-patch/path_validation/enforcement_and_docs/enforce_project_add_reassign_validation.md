# Enforce Project Add/Reassign Validation

**Goal**: `project --add`/`--reassign` reject a non-existent path (`E_NOTFOUND`) and an existing directory lacking `__threads__/` (`E_ARGUMENT`), instead of silently storing either.
**Pre-conditions**:
- [ ] `add_shared_path_validation_helper.md` merged — `paths::require_existing_dir` available
**Success Gates**:
- ⬜ `cargo test --test cmd_project` passes with new tests for both rejection tiers and every existing happy-path test upgraded to a real `__threads__/`-containing fixture
**References**: `__reports__/umbod-path-validation/00-notice_v0.md`; plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 4

## Step 1: Upgrade test fixtures and add rejection tests
**Goal**: Prove the current silent-accept bug and set up fixtures for the fix.
**Implementation Logic**:
`tests/cmd_project.rs` has 12 tests exercising `--add`/`--reassign`; every one of them points at a bare `tempdir()` with no `__threads__/` subdirectory — this is a near-full-file fixture pass, not a single-test edit. Add a small inline helper (local to this file, per the `cmd_discover.rs` precedent — do NOT promote it to `tests/common/`, to avoid an independent-worktree collision with the `fail_fast_root_resolution` leaf's own test-fixture additions) that creates a tempdir with `__threads__/` inside it, and repoint every existing happy-path test at that. Add new tests: `--add`/`--reassign` reject a path that doesn't exist (expect `E_NOTFOUND`/exit 4), and reject a path that exists but lacks `__threads__/` (expect `E_ARGUMENT`/exit 8). Add matching unit tests in `src/config.rs`'s own `#[cfg(test)] mod tests` directly against `ProjectRegistry::add`/`reassign`. This step is expected to FAIL for the two new rejection tests (current code silently accepts both bad inputs) while the fixture-upgraded happy-path tests should still pass unchanged (they're fixture upgrades, not behavior probes).
**Deliverables**: `tests/cmd_project.rs` (inline fixture helper + all `--add`/`--reassign` tests repointed + 2 new rejection tests), `src/config.rs` (`#[cfg(test)] mod tests`: 2 new unit tests)
**Consistency Checks**: `cargo test --test cmd_project` (expected: FAIL)
**Commit**: `test(config): cover project add/reassign path-validation rejection`

## Step 2: Implement the two-tier validation
**Goal**: Make `ProjectRegistry::add`/`reassign` actually enforce both tiers.
**Implementation Logic**:
In `ProjectRegistry::add` and `::reassign` (`src/config.rs`), replace the call to the local `absolutize_if_relative` with `paths::require_existing_dir(&path)`, mapping its error to `UmbodError::NotFound(e.to_string())`. On success, call `topics::is_umbod_project` (already `pub(crate)`, no visibility change needed) on the resolved path; if false, return `UmbodError::InvalidArgument(format!("`{}` is not an umbod project (no __threads__/ found); run `umbod init` there first", path.display()))`. Delete the now-unused local `absolutize_if_relative` once both call sites are migrated. If `absolutize_if_relative` turns out to be used anywhere else in `config.rs` beyond `add`/`reassign`, report that as a finding before deleting it.
**Deliverables**: `src/config.rs` (`ProjectRegistry::add`, `::reassign`, deletion of `absolutize_if_relative`)
**Consistency Checks**: `cargo test --test cmd_project` (expected: PASS)
**Commit**: `fix(config): validate project add/reassign paths before storing`

## Step 3: Full regression
**Goal**: Confirm no regressions in the wider config/project surface.
**Implementation Logic**:
Run the full test suite, since `config.rs`'s unit tests and any other consumer of `ProjectRegistry` could be affected.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `chore(config): verify no regressions from project path validation`
