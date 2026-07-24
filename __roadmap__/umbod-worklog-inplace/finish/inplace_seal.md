# Remove --worklog; seal WORKLOG in place

**Goal**: Delete the `--worklog` flag end-to-end and switch `write_cycle_files` from copy-in to sealing the already-present in-place WORKLOG, keeping the whole crate + test suite compiling and green.
**Pre-conditions**:
- [ ] Leaf `begin_template` merged into the integration branch (template + helpers exist; fresh cycles have a WORKLOG on disk)
- [ ] On a task branch cut from the current integration tip; build/test at `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ No `worklog_file`/`--worklog`/`worklog:` remains in `src/` (grep clean)
- ⬜ `write_cycle_files` writes HANDOFF+ARTIFACTS and seals the existing WORKLOG via `set_readonly` (no `fs::read` of any source path)
- ⬜ All 10 flag-touching test files compile and pass; each retains its original assertion intent (no hollowed-out tests)
- ⬜ `cargo build && cargo clippy --all-targets && cargo test` clean
**References**: [R01 §3, §5](../../../__reports__/umbod-worklog-inplace/00-test_definition_v0.md) — fixtures strategy + anti-redundancy for the 10-file churn

## Step 1: Seal-in-place in write_cycle_files; drop library worklog_file
**Goal**: Replace the WORKLOG copy-in with an in-place seal.
**Implementation Logic**:
In `cycles.rs`, excise the WORKLOG block (`491-495`: the `fs::read(args.worklog_file)` + `write_then_readonly` to `WORKLOG.md`).
Replace with a seal of the existing file: verify `cycle_dir.join("WORKLOG.md")` exists (typed error if not) and `set_readonly` it — reuse the existing `set_readonly` free fn (broaden visibility or add a thin `seal_file(path)` wrapper); do NOT re-read or overwrite its bytes.
Remove the `worklog_file: &'a Path` field from library `FinishCycleArgs<'a>` (`379-391`). HANDOFF+ARTIFACTS synthesis is unchanged and still runs first.
**Deliverables**: `src/cycles.rs::write_cycle_files` (WORKLOG copy-in removed, in-place seal added); `set_readonly`/`seal_file` reused for WORKLOG; `FinishCycleArgs<'a>` without `worklog_file`.
**Consistency Checks**: `test -z "$(grep -rn 'args.worklog_file' src/cycles.rs)" && cargo build` (expected: PASS)
**Commit**: `refactor(umbod-cycles): seal the in-place WORKLOG instead of copying from a source path`

## Step 2: Remove --worklog from the CLI + owned args + call chain
**Goal**: Delete the flag and thread its removal through every non-test caller.
**Implementation Logic**:
Remove the clap `worklog: PathBuf` arg (`cli.rs:458-469`); drop `worklog` from the `Command::FinishCycle` destructure and the forwarded arg in `main.rs` (`282-307`); drop `worklog_file: &Path` from the `finish_cycle` shim in `mod.rs` (`90-118`); drop `worklog_file` from the owned `FinishCycleArgs` (`finish_cycle.rs:104-123`), the `LibFinishCycleArgs` projection (`328-334`), and the `run_and_print`/`run_and_print_as` signatures + bodies (`1185-1250`).
This is a breaking CLI change: author the git commit with a `BREAKING CHANGE:` footer (the `cliff.toml` flip in the release leaf keeps the bump minor).
**Deliverables**: `src/cli.rs` (no `--worklog`), `src/main.rs` (destructure/forward updated), `src/commands/llm/mod.rs` (shim param dropped), `src/commands/llm/finish_cycle.rs` (owned `FinishCycleArgs`, projection, `run_and_print`/`run_and_print_as` updated).
**Consistency Checks**: `test -z "$(grep -rn worklog src/cli.rs src/main.rs)" && cargo build --bin umbod` (expected: PASS)
**Commit**: `feat(umbod-cli): remove the finish-cycle --worklog flag`

## Step 3: Reshape the 10 flag-touching test files
**Goal**: Make every worklog-touching test compile and keep its real assertion.
**Implementation Logic**:
In each of `cmd_finish_cycle.rs`, `handoff_io.rs`, `cycle_immutability.rs`, `cmd_dashboard.rs`, `validate_checks.rs`, `roadmap_integration.rs`, `cmd_identity.rs`, `commit_format.rs`, `cmd_next_begin_flow.rs`, `cmd_abort_cycle.rs`: drop the `worklog`/`worklog_file` field/arg and the `write_worklog` scratch fixture.
Where a test's real subject is unrelated to WORKLOG, seed a valid WORKLOG with `edit_worklog_in_place(cycle_dir, "...")` after begin-cycle so the unauthored gate is not tripped incidentally.
Delete the now-dead `.gitignore` scratch entries (`worklog.md`/`worklog*.md`/`wl.md`) from the test fixtures. Do NOT weaken any existing assertion (R11). Model the in-cycle WORKLOG fixture on `precommit_e2e.rs::seal_cycle`.
**Deliverables**: the 10 test files updated to the flag-free, in-place model; shared `edit_worklog_in_place` helper referenced; dead gitignore lines removed.
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `test(umbod): migrate finish-cycle tests to the in-place WORKLOG model`
