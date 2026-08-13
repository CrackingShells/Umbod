# E2E: PI+agent answer/dismiss session

**Goal**: Add the one test that crosses the PI-on-main / agent-on-topic-branch process boundary that in-process tests cannot reach, exercising answer, dismiss, clear, and agent revise end to end (plan §Bash e2e).
**Pre-conditions**:
- [ ] All three L2 leaves merged: `./target/release/umbod answer --help` and `./target/release/umbod ask --help` exit 0.
- [ ] `tests/e2e/05_phantom_dirty_gate.sh` exists (next-in-sequence numbering) and `tests/e2e/lib.sh` provides `run_umbod`, `run_umbod_expect_fail`, `assert_clean`, `assert_all_pi_files_consistent`.
**Success Gates**:
- ⬜ [run] `bash tests/e2e/06_questions_answer_dismiss.sh <bin>` exits 0.
- ⬜ [static] Registered in `tests/e2e_scenarios.rs` (`grep -q 06_questions_answer_dismiss tests/e2e_scenarios.rs`).
- ⬜ [run] `cargo test --test e2e_scenarios` green with the new scenario.
**References**: Approved plan §"Bash e2e"; harness `tests/e2e/lib.sh`, `tests/e2e/02_full_cycle.sh` (branch-discipline exemplar), `tests/e2e_scenarios.rs` (`run_scenario`).

## Step 1: Author and register the scenario
**Goal**: A correct-branch-order recipe proving CRUD + dismiss + clear across the boundary.
**Implementation Logic**:
Write `tests/e2e/06_questions_answer_dismiss.sh` in the harness idiom. Correct branch order (a mis-ordered `finish-cycle` would trip `assert_head_on_working_branch`): seed a question on `main`; `checkout topic/<slug>`; `begin-cycle`; `ask -i Q-001 "corrected" --revise` from the topic branch; `checkout main`; `answer -t <partial> -i Q-001 "text"` (partial pattern) and assert `open → answered`; `answer -t <slug> -i Q-001 --dismiss` (no TEXT) and assert the auto-fill reason appears in `questions --status dismissed --full`; `answer -t <slug> -i Q-001 --clear` and assert it reverts to `answered` (not open) via `questions -i Q-001 --json`; `checkout topic/<slug>`; `finish-cycle`; `checkout main`; `ack`; repo-clean assertions. Register in `tests/e2e_scenarios.rs` via `run_scenario`.
**Deliverables**: `tests/e2e/06_questions_answer_dismiss.sh`, `tests/e2e_scenarios.rs` (registration).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && bash tests/e2e/06_questions_answer_dismiss.sh ./target/release/umbod && cargo test --test e2e_scenarios 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-e2e): PI+agent answer/dismiss/clear session`
