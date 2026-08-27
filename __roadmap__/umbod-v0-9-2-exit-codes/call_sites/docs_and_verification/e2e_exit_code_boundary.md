# E2E Exit Code Boundary

**Goal**: Prove the corrected exit codes at the real process boundary, where the in-process downcast tests cannot see.
**Pre-conditions**:
- [ ] All seven `call_sites/` leaves merged
- [ ] `cargo build --release` succeeds on the integration branch
- [ ] The existing seven `tests/e2e/*.sh` scenarios pass
**Success Gates**:
- ⬜ `bash tests/e2e/08_exit_codes.sh target/release/umbod` exits 0, having asserted real `$?` values for 4, 7, 8 and 2
- ⬜ The script FAILS if any asserted command returns the wrong code — demonstrated by temporarily inverting one expectation
- ⬜ `cargo test --test e2e_scenarios` runs the new scenario alongside the existing seven
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Evidence](../../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the two live captures this script must now show as fixed

## Step 1: Write the boundary scenario
**Goal**: Assert process exit codes, not error types.
**Implementation Logic**:
Add `tests/e2e/08_exit_codes.sh` following the conventions in `tests/e2e/lib.sh` and the existing seven
scenarios: take the binary path as `$1`, build a throwaway repo, run each command, capture `$?`
immediately, and compare against the expected number.
Cover at minimum one case per category: an unknown topic slug (expect 4), a policy refusal such as
`priority` on a closed topic (expect 7), a malformed slug via `init` (expect 8), and a corrupted
`STATUS.md` (expect 2). Include the two captures R01 recorded as broken —
`umbod close nonexistent-topic` and `umbod priority nonexistent-topic high` — which must now both
return 4 where they previously returned 15.
WHY this exists as a shell scenario rather than more Rust tests: `tests/e2e/lib.sh` documents that
in-process tests share a warm `Repository`/index and could not observe two real defects. The in-process
`expect_*` helpers assert the error TYPE and trust `format_error` to translate it; only a subprocess
observes the code the shell actually receives.
Capture `$?` on the line immediately after each command. Any intervening command — an `echo`, a pipe —
overwrites it, which is the classic way this kind of script silently asserts nothing.
**Deliverables**: `skills/umbod/scripts/umbod/tests/e2e/08_exit_codes.sh` — one assertion per category plus the two R01 regression captures
**Consistency Checks**: `bash tests/e2e/08_exit_codes.sh target/release/umbod` (expected: PASS)
**Commit**: `test(e2e): assert real process exit codes at the CLI boundary`

## Step 2: Prove the script can fail
**Goal**: Rule out a scenario that passes without asserting anything.
**Implementation Logic**:
Temporarily invert one expected code (e.g. expect 7 where 4 is correct), run the script, and confirm it
exits non-zero and names the failing command. Then restore the correct expectation.
A green e2e script that cannot fail is worse than no script, because it converts an unchecked area into
a false guarantee. `tests/e2e/lib.sh` exists precisely because two defects hid from tests that looked
adequate. Record in the Progress note the exact inversion tried and the failure output observed — that
record is the evidence the script has teeth.
Do not commit the inverted expectation.
**Deliverables**: none (verification only); Progress note recording the inversion tried and the observed failure output
**Consistency Checks**: `bash tests/e2e/08_exit_codes.sh target/release/umbod` (expected: PASS)
**Commit**: `test(e2e): confirm the exit-code scenario fails on a wrong expectation`

## Step 3: Wire the scenario into the Rust harness
**Goal**: Keep the script from rotting unnoticed.
**Implementation Logic**:
Add a `#[test]` to `tests/e2e_scenarios.rs` for `08_exit_codes.sh`, matching the existing per-script
wrapper pattern: pass `env!("CARGO_BIN_EXE_umbod")` as `$1`, drive it with `Command::new("bash")`, and
print the FULL captured stdout/stderr on failure.
That file's module header states the rationale — a shell script nobody runs is a shell script nobody
notices breaking. Follow the established idiom exactly rather than inventing a variant.
Note the existing scenarios are driven with `CARGO_BIN_EXE_umbod` while step 1 ran against
`target/release/umbod`. Confirm the scenario passes under BOTH, since the debug and release binaries can
differ; if it does not, that is a finding worth reporting.
**Deliverables**: `skills/umbod/scripts/umbod/tests/e2e_scenarios.rs` — a `#[test]` wrapper for `08_exit_codes.sh`
**Consistency Checks**: `cargo test --test e2e_scenarios` (expected: PASS)
**Commit**: `test(e2e): register the exit-code scenario in the harness`

## Step 4: Full regression
**Goal**: Confirm the campaign closes green.
**Implementation Logic**:
Run the full suite plus every e2e scenario. This is the last gate before the coordinator's level-2
integration review and the `main`-side release, so a failure here blocks the release rather than being
worked around.
**Deliverables**: none (verification only); Progress note with the final pass count for comparison against the 1284-test baseline
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(e2e): final regression before the v0.9.2 release`
