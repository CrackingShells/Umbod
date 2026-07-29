# End-to-end bash scenario harness

**Goal**: Add a CLI-level scenario harness that drives the compiled binary across realistic PI + worker sessions, asserting repository cleanliness after every command — the layer the suite entirely lacks and the only one that reproduces the field symptom.
**Pre-conditions**:
- [ ] `tests/common/` merged (supplies `umbod_bin`)
- [ ] Baseline `cargo test` = 923 passed / 0 failed
**Success Gates**:
- ⬜ `04_scope_discipline.sh` and `05_phantom_dirty_gate.sh` FAIL against the unfixed code, with the failure output recorded — this is the campaign's entry evidence
- ⬜ `01`–`03` PASS against the unfixed code (they must not be blocked by the bug under test, or they are testing the wrong thing)
- ⬜ Every scenario runs green via `cargo test --test e2e_scenarios` once all migrations land
- ⬜ Scenarios pass with a hostile global gitconfig present (proved by setting `GIT_CONFIG_GLOBAL` to a file with `init.defaultBranch=trunk` and `commit.gpgsign=true`)
- ⬜ No scenario leaves a directory behind outside `$TMPDIR`, and none touches the real repository
**References**: [R01 Test Definition](../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risks R1 (stale index) and R3 (sweep-stop behaviour change), and why library-level tests structurally cannot catch either

## Step 1: Scenario library and the five scenarios, authored to fail
**Goal**: Deterministic, re-runnable bash scenarios that simulate the PI and worker roles as command sequences, wired into `cargo test` so they cannot rot.
**Implementation Logic**:
All 923 existing tests call library functions in-process (`run_ack(...)`, `run_begin_cycle(...)`). None drives the compiled binary across a multi-command session. That is not merely a coverage gap: a library test can hold a `Repository` handle with a warm in-process index cache, whereas a fresh `umbod` process per command cannot, so the CLI path exercises index *persistence* the Rust tests cannot reach — exactly where this bug lives.

Scripts live under `tests/e2e/` (cargo compiles only top-level `tests/*.rs`, so non-`.rs` files there are inert). `tests/e2e_scenarios.rs` is a thin `#[test]`-per-script wrapper passing `env!("CARGO_BIN_EXE_umbod")` as `$1`, following the `Command::new("bash")` idiom already used in `tests/roadmap_integration.rs:115` and the `CARGO_BIN_EXE_umbod` idiom in `tests/cmd_questions.rs:808`. The wrapper is what keeps the harness honest — a harness that only runs when someone remembers it rots — while the scripts stay independently runnable for debugging.

`lib.sh` provides `new_sandbox` (`mktemp -d` + `git init` + pinned identity + `trap cleanup EXIT`), `run_umbod` (invoke, capture, assert exit status), `assert_clean` (`git status --porcelain` empty), and `assert_three_hash` (per file: `git ls-files -s` vs `git rev-parse HEAD:<p>` vs `git hash-object <p>`, printing the triple on failure). `assert_three_hash` is the original diagnostic promoted to a maintained assertion; the invariant is asserted after EVERY command, not just at the end, so a failure names the command that dirtied the repo.

Determinism is specified, not hoped for: `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_SYSTEM=/dev/null` so the developer's `init.defaultBranch`, `commit.gpgsign`, or hooksPath cannot leak in; `NO_COLOR=1` and `--format json` where output is parsed, so assertions never depend on the ANSI canon; `set -euo pipefail` with the sandbox path printed on failure for post-mortem. Note the hook gotcha per scenario: `umbod init` installs a pre-commit hook that spawns `umbod validate`; umbod's own commits go through libgit2 and bypass hooks, but any scenario running a manual `git commit` fires it and needs the binary on `PATH` (`tests/precommit_e2e.rs` is the reference). No network and no `dirtree-rdm` dependency — roadmap-ref paths are pre-created as plain files.

Note on the Consistency Check below: `FAIL` is the CORRECT expected result for this leaf. `04` and `05` are authored against unfixed code and must go red; `01`–`03` must pass. A green run here would mean the scenarios are not exercising the defect.

Scenario `05` encodes the PI's reported symptom directly: after `ack`, assert clean AND assert the next `begin-cycle` is not refused. Scenario `04` stages an unrelated `draft.md` with HEAD already on `topic/<slug>` — the reachable path, since `checkout_branch` short-circuits at `git_ops.rs:186` before its dirty-tree gate — and asserts it stays out of the commit tree and staged in the index. Both must be observed failing first.
**Deliverables**: `skills/umbod/scripts/umbod/tests/e2e/lib.sh` (`new_sandbox`, `cleanup`, `run_umbod`, `assert_clean`, `assert_three_hash`, `assert_not_in_tree`, `assert_staged`); `tests/e2e/01_pi_lifecycle.sh`; `tests/e2e/02_full_cycle.sh`; `tests/e2e/03_multi_cycle.sh`; `tests/e2e/04_scope_discipline.sh`; `tests/e2e/05_phantom_dirty_gate.sh`; `tests/e2e_scenarios.rs` (one `#[test]` per script plus a shared `run_scenario` helper).
**Consistency Checks**: `cargo test --test e2e_scenarios` (expected: FAIL)
**Commit**: `test(umbod-e2e): add CLI-level scenario harness asserting cleanliness after every command`
