# Unauthored gate + L3 exemption + reclaim split

**Goal**: Make `finish-cycle` refuse an unauthored WORKLOG with a typed error before any write, exempt the active WORKLOG from the clean-tree gate, and re-scope reclaim so it never touches WORKLOG.
**Pre-conditions**:
- [ ] Leaf `inplace_seal` merged (flag gone; seal-in-place live)
- [ ] On a task branch cut from the current integration tip; build/test at `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ finish-cycle refuses (typed `UmbodError::Refused`, exit 7 — never `E_INTERNAL`) when WORKLOG is empty or byte-equal to the template, with NO HANDOFF/ARTIFACTS written
- ⬜ L3 gate passes with only the active cycle's WORKLOG dirty, still refuses on any other stray file (including a different topic's or a stale cycle's WORKLOG)
- ⬜ A fresh, never-crashed cycle is NOT diagnosed as a pre-tag orphan; reclaim removes only HANDOFF/ARTIFACTS (logged by name) and never deletes WORKLOG
- ⬜ `cargo build && cargo clippy --all-targets && cargo test` clean
**References**: [R01 §1, §2b, §2d, §2e](../../../../__reports__/umbod-worklog-inplace/00-test_definition_v0.md) — risks + gate/exemption/reclaim matrices

## Step 1: Unauthored-refusal gate (fail before any write)
**Goal**: Reject a never-edited WORKLOG cleanly and atomically.
**Implementation Logic**:
In `run_finish_cycle_as`, after the STATUS-transition validation and BEFORE `write_cycle_files` (~:318), read `cycle_dir.join("WORKLOG.md")` and call `worklog_is_unauthored(&bytes, &topic.slug, cycle_n)` (the shared helper from `begin_template`).
If unauthored (empty or byte-equal to the rendered template), return `Err(UmbodError::Refused(<clear message naming the WORKLOG path>).into())` — never a bare `anyhow!`/`bail!` (would fall through to `E_INTERNAL`).
Because this precedes `write_cycle_files`, a refusal leaves no partial HANDOFF/ARTIFACTS. Open the file read-only for the check (safe on a previously-sealed retry).
**Deliverables**: unauthored-gate block in `src/commands/llm/finish_cycle.rs` (uses `crate::cycles::worklog_is_unauthored`, returns `UmbodError::Refused`).
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(umbod-finish-cycle): refuse an unauthored WORKLOG before writing any cycle files`

## Step 2: L3 clean-tree exemption for the active WORKLOG
**Goal**: Let the one expected-dirty file pass while everything else still refuses.
**Implementation Logic**:
Give `assert_clean_working_tree` an exempt-path parameter and pass the active cycle's relative path `__threads__/<slug>/cycles/cycle-NNN/WORKLOG.md` (built from `topic.slug` + `cycle_dir_name(cycle_n)`, both in scope at the `:298` call site).
Skip exactly that one path when collecting offenders — match on the full relative path, NOT a filename/prefix suffix (guards R3: must not exempt other topics' or stale cycles' WORKLOGs). Every other untraced/modified path still becomes an offender.
**Deliverables**: `src/commands/llm/finish_cycle.rs::assert_clean_working_tree` (new exempt-path arg) + updated call site (`:298`) passing the active-cycle WORKLOG path.
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `fix(umbod-finish-cycle): exempt the active cycle WORKLOG from the L3 clean-tree gate`

## Step 3: Reclaim split — never delete WORKLOG; log removals
**Goal**: Re-scope orphan detection/cleanup to the finish-synthesized files only.
**Implementation Logic**:
Add `FINISH_SYNTHESIZED_FILES: [&str; 2] = ["HANDOFF.md", "ARTIFACTS.md"]` in `cycles.rs` beside `CYCLE_FILES`.
Re-scope `pre_tag_orphan_engaged` (`finish_cycle.rs:467-476`) to test existence of `FINISH_SYNTHESIZED_FILES` only — its old `any CYCLE_FILES exists` premise is false now that WORKLOG always exists on a fresh cycle (would misdiagnose every in-flight cycle as an orphan).
In `reclaim_pre_tag_orphan` (`506-536`): iterate `FINISH_SYNTHESIZED_FILES` for the relax+unlink; for WORKLOG, only relax its read-only bit (so a post-crash retry can re-seal) — never unlink it; emit a log line naming each file actually removed (no silent deletion). The STATUS-from-HEAD restore is unchanged.
**Deliverables**: `src/cycles.rs::FINISH_SYNTHESIZED_FILES`; `src/commands/llm/finish_cycle.rs::pre_tag_orphan_engaged` (re-scoped), `reclaim_pre_tag_orphan` (WORKLOG preserved+relaxed, removals logged).
**Consistency Checks**: `cargo clippy --all-targets && cargo test finish_cycle_reclaims finish_cycle_does_not_reclaim_tagged_cycle` (expected: PASS)
**Commit**: `fix(umbod-finish-cycle): scope pre-tag reclaim to synthesized files, preserve and log WORKLOG`
