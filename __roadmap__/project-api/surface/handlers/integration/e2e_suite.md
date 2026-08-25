# e2e + integration tests

**Goal**: Cover the project API through the real binary — extend the bash e2e harness with config isolation, add a project/discover scenario, and prove the cross-leaf rooting seam.
**Pre-conditions**:
- [ ] `root_resolution`, `project_command`, `discover_command` merged
**Success Gates**:
- ⬜ New scenario `07_project_discover.sh` passes via the cargo e2e runner [run]
- ⬜ `UMBOD_CONFIG_DIR` isolation is set in `new_sandbox`; no test touches real `~/.config/umbod` [static]
- ⬜ Cross-leaf seam holds: `umbod project foo --add <p> --confirm` then `umbod --project foo status` roots at `<p>` [run]
**References**: `tests/e2e/lib.sh:70-72` (isolation exports), `tests/e2e/lib.sh` (`new_sandbox`/`run_umbod`/`assert_clean`), `tests/e2e_scenarios.rs` (runner), `tests/common/mod.rs`

## Step 1: Harden the harness + scenario

**Goal**: Add config isolation to the sandbox and a full project/discover bash scenario.
**Implementation Logic**:
In `tests/e2e/lib.sh`, extend `new_sandbox` to `export UMBOD_CONFIG_DIR="$SANDBOX_DIR/.config/umbod"` right beside the existing `GIT_CONFIG_GLOBAL`/`NO_COLOR` exports — the same "neutralize ambient global before touching the filesystem" idiom, not a parallel mechanism. Add `tests/e2e/07_project_discover.sh` exercising: `project --add` preview vs `--confirm` apply, `project` list/show, `--rename`/`--reassign`/`--remove`, and `discover` over a fixture tree (± `--recursive`, a collision skip), using `run_umbod`/`run_umbod_expect_fail`/`assert_clean`. Register `07_project_discover.sh` in `tests/e2e_scenarios.rs` the same way `01`–`06` are.
**References**: `tests/e2e/lib.sh`; `tests/e2e/06_questions_answer_dismiss.sh` (scenario shape).
**Deliverables**: `tests/e2e/lib.sh` (`UMBOD_CONFIG_DIR` export in `new_sandbox`); `tests/e2e/07_project_discover.sh`; `tests/e2e_scenarios.rs` (registers 07).
**Consistency Checks**: `cargo test --test e2e_scenarios` (expected: PASS)
**Commit**: `test(umbod-e2e): isolate config dir and add project/discover scenario`

## Step 2: Rust integration tests + rooting seam

**Goal**: Add binary-level integration tests including the registry↔rooting seam.
**Implementation Logic**:
Ensure `tests/cmd_project.rs` and `tests/cmd_discover.rs` (authored in the handler leaves) pull sandbox/fixtures from `tests/common/mod.rs` rather than re-deriving them; add any missing helper to `tests/common` (e.g. a `with_config_dir` guard) rather than inlining env mutation per test. Add an explicit cross-leaf test: seed a project via `umbod project <name> --add <p> --confirm`, then run `umbod --project <name> status` and assert it operated on `<p>` (the value written by the project command is the one the resolver reads back).
**References**: `tests/common/mod.rs:27-36` (re-exports); `tests/cmd_doctor.rs` (binary-invocation shape).
**Deliverables**: `tests/common/mod.rs` (config-dir helper if needed); `tests/cmd_project_root_seam.rs` (add-then-`--project` seam).
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `test(umbod-e2e): cover project/discover integration and rooting seam`
