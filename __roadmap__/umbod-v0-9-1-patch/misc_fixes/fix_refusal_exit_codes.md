# Fix Refusal Exit Codes

**Goal**: Make `reopen`'s `--confirm` refusal and the shared FSM-illegal-transition refusal (close/pause/resume/reopen) exit 7 (`E_REFUSED`) instead of 15 (`E_INTERNAL`).
**Pre-conditions**:
- [ ] `skills/umbod/scripts/umbod/src/commands/pi/reopen.rs:62` and `state_change.rs:62-66` still use bare `anyhow!(...)` (confirmed this session)
**Success Gates**:
- ⬜ `cargo test --test cmd_state_transitions` passes with all five refusal tests asserting exit code 7 / `UmbodError::Refused`, not string-contains
**References**: `__reports__/umbod-cli/03-reopen_refused_code_and_canon_path_v0.md` — bug A; plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 1

## Step 1: Tighten existing refusal tests to assert the exit code
**Goal**: Prove the current bug with an exit-code assertion before fixing it.
**Implementation Logic**:
`tests/cmd_state_transitions.rs` has five refusal-style tests (`pause_refuses_when_closed`, `resume_refuses_active`, `close_refuses_already_closed`, `reopen_without_confirm_refuses`, `reopen_refuses_when_active`) that today only assert `err.to_string().contains(...)`. Tighten each to also assert the concrete error kind and exit code, following the existing in-process idiom already used in `tests/cmd_pi_branch_alignment.rs`/`tests/worklog_inplace.rs`: `err.chain().find_map(|e| e.downcast_ref::<UmbodError>())`, then `assert!(matches!(refused, UmbodError::Refused(_)))` and `assert_eq!(refused.exit_code(), 7)`. Import `umbod::ux::error::UmbodError` into this test file (not currently imported there). This step is expected to FAIL against the current code, since today both refusal paths return a bare `anyhow!` that downcasts to nothing and falls through to the `E_INTERNAL`/15 default — that failure is the proof the bug exists.
**Deliverables**: `tests/cmd_state_transitions.rs` (new `use umbod::ux::error::UmbodError;`, tightened assertions in all five refusal tests)
**Consistency Checks**: `cargo test --test cmd_state_transitions` (expected: FAIL)
**Commit**: `test(pi): assert E_REFUSED exit code on lifecycle refusal paths`

## Step 2: Fix both refusal sites
**Goal**: Return the typed `UmbodError::Refused` instead of a bare `anyhow!` at both sites.
**Implementation Logic**:
In `src/commands/pi/reopen.rs:62`, replace `Err(anyhow!("umbod reopen requires --confirm"))` with `Err(UmbodError::Refused("umbod reopen requires --confirm".to_owned()).into())`, mirroring the exact precedent at `src/commands/pi/answer.rs:227-232`'s ambiguous-topic refusal. In `src/commands/pi/state_change.rs:62-66`, replace the `map_err(|e| anyhow!("refusing to apply `{trigger:?}` to topic `{slug}` (state {from}): {e}"))` closure body with `map_err(|e| UmbodError::Refused(format!("refusing to apply `{trigger:?}` to topic `{slug}` (state {from}): {e}")).into())`. Both files need a new `use crate::ux::error::UmbodError;` import (confirmed neither currently imports it). `state_change.rs`'s fix is shared by `apply_state_change`'s single call site used by `pause`/`resume`/`close`/`reopen` alike, so this one change fixes the exit code for all four lifecycle verbs' illegal-transition refusal, not reopen alone. If either site's surrounding code has changed shape since this session's research, report that as a spec defect rather than force-fitting the substitution.
**Deliverables**: `src/commands/pi/reopen.rs` (import + line 62), `src/commands/pi/state_change.rs` (import + lines 62-66)
**Consistency Checks**: `cargo test --test cmd_state_transitions` (expected: PASS)
**Commit**: `fix(pi): return E_REFUSED instead of E_INTERNAL on lifecycle refusal paths`

## Step 3: Full regression
**Goal**: Confirm no regressions elsewhere from the error-type change.
**Implementation Logic**:
Run the full test suite and the e2e PI-lifecycle script, since `state_change.rs`'s fix touches a shared code path exercised by four different commands.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo test && bash tests/e2e/01_pi_lifecycle.sh` (expected: PASS)
**Commit**: `chore(pi): verify no regressions from refusal exit-code fix`
