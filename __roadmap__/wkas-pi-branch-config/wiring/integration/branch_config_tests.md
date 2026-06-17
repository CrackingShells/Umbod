# Branch-config tests

**Goal**: Lock the configurable-branch behavior across gate, init, and both cycle merges with integration tests.
**Pre-conditions**:
- [ ] `init_gating` and `cycle_merges` done; `cargo build` green
**Success Gates**:
- ⬜ `cargo test` green (new branch-config cases included) `[run]`
- ⬜ `cargo clippy --all-targets -- -D warnings` clean `[run]`
**References**: `tests/cmd_pi_branch_alignment.rs` (existing branch-alignment harness to extend); `tests/cmd_init.rs`, `tests/cmd_begin_cycle.rs`, `tests/cmd_finish_cycle.rs` (existing temp-repo harnesses — pattern for setting git config + driving commands)

## Step 1: gate + init branch-config tests
**Goal**: Prove the configured working branch governs the PI gate and init.
**Implementation Logic**:
Extend `tests/cmd_pi_branch_alignment.rs` (and `tests/cmd_init.rs` for init): in a temp repo with `git config wkas.pi.branch dev` set and a `dev` branch checked out, a PI mutating command (e.g. `inbox` or `ack`) succeeds on `dev` and is `E_REFUSED` (exit 7) on `main`; with NO config set, the existing default-`main` behavior is unchanged (command succeeds on `main`, refused elsewhere). Add an init case: `wkas init` off the configured working branch is refused (exit 7).
**Deliverables**: `tests/cmd_pi_branch_alignment.rs` (`gate_honors_configured_branch`, `gate_defaults_to_main_when_unset`), `tests/cmd_init.rs` (`init_refused_off_working_branch`)
**Consistency Checks**: `cargo test --test cmd_pi_branch_alignment --test cmd_init` (expected: PASS)
**Commit**: `test(wkas-pi-branch-config): assert gate and init honor wkas.pi.branch`

## Step 2: cycle-merge branch-config tests
**Goal**: Prove begin/finish-cycle merge against the configured branch.
**Implementation Logic**:
In `tests/cmd_begin_cycle.rs` and `tests/cmd_finish_cycle.rs`, add a case with `wkas.pi.branch=dev`: drive a cycle and assert the begin-cycle sync merges from `dev` into `topic/<slug>` and the finish-cycle merge-back targets `dev` (inspect the resulting merge commit's parents / the branch tip), not `main`. Keep an existing default-`main` case passing to prove no regression.
**Deliverables**: `tests/cmd_begin_cycle.rs` (`begin_cycle_syncs_from_configured_branch`), `tests/cmd_finish_cycle.rs` (`finish_cycle_merges_back_to_configured_branch`)
**Consistency Checks**: `cargo test --test cmd_begin_cycle --test cmd_finish_cycle` (expected: PASS)
**Commit**: `test(wkas-pi-branch-config): assert cycle merges honor wkas.pi.branch`

## Step 3: full suite + clippy gate
**Goal**: Confirm the whole campaign is green end to end.
**Implementation Logic**:
Run the full `cargo test` and `cargo clippy --all-targets -- -D warnings`; resolve any lint surfaced by the new code or tests. No new behavior — this step is the campaign-wide green gate.
**Deliverables**: (no new files — green-gate step; fixes only if lints surface)
**Consistency Checks**: `cargo test && cargo clippy --all-targets -- -D warnings` (expected: PASS)
**Commit**: `test(wkas-pi-branch-config): green full suite and clippy`
