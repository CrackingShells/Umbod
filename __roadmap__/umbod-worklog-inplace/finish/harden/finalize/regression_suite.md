# Net-new adversarial regression tests

**Goal**: Add the risk-driven regression coverage from R01 that would have caught the original bug and guards the new edges, with no tautological or duplicated tests.
**Pre-conditions**:
- [ ] Leaf `safety_gates` merged (all behavior under test exists on the integration branch)
- [ ] On a task branch cut from the current integration tip; build/test at `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ Every test maps to a named R01 risk row and fails if that behavior regresses
- ⬜ No excluded-tautological test is present (`WORKLOG.md exists`, `workspace builds`, `reclaim doesn't panic`)
- ⬜ `cargo test` green
**References**: [R01 §2, §4, §5](../../../../../__reports__/umbod-worklog-inplace/00-test_definition_v0.md) — matrix, coverage-gap closure, anti-redundancy

## Step 1: Master regression pin + unauthored/seal core
**Goal**: Structurally falsify the original data-loss bug and pin the gate/seal core.
**Implementation Logic**:
Add: (1) master pin — author a large, idiosyncratic WORKLOG in place (no scratch file anywhere), finish, assert byte-identity at three checkpoints (pre-finish, sealed-on-disk, blob in the tagged commit's tree) in ONE test with sequential asserts.
(2) unauthored gate — empty and template-equal both refuse with `UmbodError::Refused` (exit 7) and write no HANDOFF/ARTIFACTS; a one-byte edit succeeds (boundary); the gate compares against THIS cycle's template (cycle-1 fresh template refuses even though it differs from cycle-0 content).
(3) seal — successful finish leaves WORKLOG `0o444` with the agent's exact bytes.
**Deliverables**: `tests/worklog_inplace.rs` — `worklog_inplace_content_survives_to_sealed_tag` (master pin), `finish_refuses_empty_and_template_worklog_typed`, `finish_succeeds_on_minimal_edit`, `unauthored_gate_compares_current_cycle_template`, `finish_seals_worklog_0444_with_agent_bytes`.
**Consistency Checks**: `cargo test --test worklog_inplace` (expected: PASS)
**Commit**: `test(umbod): add master regression pin and unauthored/seal coverage`

## Step 2: Reclaim-split + L3-exemption scope
**Goal**: Pin the two Critical new edges (WORKLOG never reclaimed; exemption not overbroad).
**Implementation Logic**:
Add: (1) reclaim — a crashed-finish fixture with a distinctly-marked genuinely-authored WORKLOG and stale HANDOFF/ARTIFACTS: retry unlinks H/A (assert a log line names them) and leaves WORKLOG bytes intact.
(2) orphan predicate — a fresh, never-crashed cycle (WORKLOG present, H/A absent) is NOT diagnosed as an orphan.
(3) L3 exemption — extend the existing prefix-refusal tests into ONE table-driven test over `(path, expected_in_message)` that includes a cross-topic WORKLOG and a stale-cycle WORKLOG as offenders, plus the positive case (only the active WORKLOG dirty passes). Reshape `plant_pretag_orphan_cycle_dir` to mark WORKLOG distinctly from H/A.
**Deliverables**: `tests/worklog_inplace.rs` additions — `reclaim_preserves_worklog_and_logs_synthesized_removals`, `fresh_cycle_not_diagnosed_as_pretag_orphan`, `l3_gate_exempts_only_active_worklog` (table-driven); reshaped `plant_pretag_orphan_cycle_dir` fixture.
**Consistency Checks**: `cargo test --test worklog_inplace` (expected: PASS)
**Commit**: `test(umbod): pin reclaim-split preservation and L3-exemption scope`
