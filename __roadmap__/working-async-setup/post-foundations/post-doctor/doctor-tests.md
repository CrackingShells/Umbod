# A-4 Doctor State Tests

**Goal**: Test `wkas doctor`'s four states (OK / STALE / WARN-dirty / UNKNOWN-missing-source) and provenance embedding, consistent with the existing `tests/` suite.
**Pre-conditions**:
- [ ] `doctor.md` (A-2) is done — the `doctor` subcommand and its render modes exist
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `cargo test` covers all four doctor states and provenance embedding, and is green [run]
- ⬜ The STALE test asserts a non-zero exit and a rebuild line naming `cargo install --path <source>` (directly exercises the stale-binary hazard) [run] [behavioral]
**References**: [Approved plan §Track A · A-4 and §Verification](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the four states and the commit-without-rebuild → non-zero check · [wkas tests](../../../../skills/working-async/scripts/wkas/tests) — `cmd_*` integration-test style with `tempfile` git repos

## Step 1: Test the OK, WARN-dirty, and UNKNOWN states + provenance

**Goal**: Cover the non-stale doctor states and that provenance is embedded.

**Implementation Logic**:
Add an integration test module mirroring the existing `cmd_*` tests (temp git repo via `tempfile`, controlled HEAD). Cases:

1. OK — build SHA == source HEAD, clean tree → `doctor` exits 0, staleness reads `ok`.
2. WARN-dirty — `BUILD_GIT_DIRTY` set → exit per spec, `warn` with the dirty-provenance message.
3. UNKNOWN — `BUILD_SOURCE_DIR` does not exist / not a git repo → `unknown` with the "source not at" message.
4. Provenance — `wkas --version` (or the embedded constants) carries a 7+ char SHA.

WHY: three of the four states plus provenance are the non-staleness coverage; the STALE state gets its own step because it is the hazard-killer and deserves an isolated, named test.

**Deliverables**: `skills/working-async/scripts/wkas/tests/cmd_doctor.rs` (new; tests `doctor_ok`, `doctor_warn_dirty`, `doctor_unknown_missing_source`, `version_carries_sha`)
**Consistency Checks**: `cargo test --test cmd_doctor doctor_ok doctor_warn_dirty doctor_unknown_missing_source version_carries_sha` (expected: PASS)
**Commit**: `test(wkas-doctor): cover OK, WARN-dirty, UNKNOWN states and provenance embedding`

## Step 2: Test the STALE state (stale-binary hazard)

**Goal**: Assert that a source commit without rebuild makes `doctor` report STALE and exit non-zero.

**Implementation Logic**:
Add the STALE-state test: stand up a temp source repo, build with a known SHA, then create a new commit in the source repo so HEAD advances past `BUILD_GIT_SHA` without rebuilding. Assert `doctor` exits non-zero and the human/json output carries a STALE result whose message names `cargo install --path <BUILD_SOURCE_DIR>`. This is the regression guard for the plan's stale-binary hazard (the usd-bio/Hatchling `must run on 'main'` failure root-cause).

**Deliverables**: `skills/working-async/scripts/wkas/tests/cmd_doctor.rs` (add test `doctor_stale_after_source_commit`)
**Consistency Checks**: `cargo test --test cmd_doctor doctor_stale_after_source_commit` (expected: PASS)
**Commit**: `test(wkas-doctor): assert STALE state and rebuild hint after un-rebuilt source commit`
