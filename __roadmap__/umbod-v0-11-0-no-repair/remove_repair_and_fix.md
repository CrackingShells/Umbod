# Remove Repair And Fix

**Goal**: Delete `umbod repair` and `umbod validate --fix/--confirm`, leave `validate` a pure detector, and remove every message and doc line in this leaf's regions that suggests umbod can repair state.
**Pre-conditions**:
- [ ] Task branch cut from the integration tip after the coordinator pre-step; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign README Gotchas read in full — locked decisions, messaging rule, allow-list and region ownership are binding
**Success Gates**:
- ⬜ `src/commands/pi/repair.rs` and `tests/validate_fix.rs` no longer exist; `git grep -n "fix_violations\|FixSummary\|plan_status_fix\|run_repair\|OrphanCycleDir\|check_orphan_cycles" -- src tests examples` returns nothing
- ⬜ `umbod repair x` and `umbod validate --fix` exit 2 with a clap usage error (pinned by `help_smoke_retired_repair_and_fix_are_clap_errors`)
- ⬜ `cargo test --test help_smoke` passes with the subcommand count at 26
- ⬜ `git grep -nE "umbod repair|validate --fix|will be recreated|git restore|then 'umbod repair" -- src docs examples ../../references ../../SKILL.md` (from the crate dir) returns nothing
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; `cargo clippy --all-targets` no new warning; `cargo build --release && cargo run --example regen_docs -- --check` passes
**References**: [R01 Results Tables](../../__reports__/umbod-cli/07-repair_retirement_and_state_damage_findings_v0.md) — why each piece goes; [Campaign Gotchas](README.md) — region ownership for this leaf

## Step 1: Pin the retirement at the process boundary
**Goal**: Make the removal observable before it exists.
**Implementation Logic**:
In `tests/help_smoke.rs` remove `"repair"` from `SUBCOMMANDS`, change `help_smoke_subcommand_count` to 26 (update its comment), and add `help_smoke_retired_repair_and_fix_are_clap_errors`: spawn the binary (`common::umbod_bin()` or the file's existing spawn helper) with `repair alpha` and with `validate --fix`, assert exit code 2 and that stderr carries clap's usage error (`unrecognized subcommand` / `unexpected argument`), NOT `E_SCHEMA`. This test fails today because both commands parse.
**Deliverables**: `tests/help_smoke.rs` — `SUBCOMMANDS` without `"repair"`, `help_smoke_subcommand_count` asserting 26, new `help_smoke_retired_repair_and_fix_are_clap_errors`
**Consistency Checks**: `cargo test --test help_smoke` (expected: FAIL)
**Commit**: `test(umbod-cli): pin repair and validate --fix as retired clap errors`

## Step 2: Delete the repair command and the fix machinery
**Goal**: Remove the code paths, their tests and the dead orphan check in one coherent change.
**Implementation Logic**:
1. Delete `src/commands/pi/repair.rs`; remove `pub mod repair;` and the `repair(...)` shim from `src/commands/pi/mod.rs`; drop `fix`/`confirm` from the `validate(...)` shim and its doc.
2. `src/cli.rs`: delete `Command::Repair`; `Command::Validate` becomes a unit variant, doc `Validate every topic (read-only; exits 1 on violations)`, about `[PI/Shared] Validate topics`. `src/main.rs`: matching dispatch arms.
3. `src/validate.rs`: delete the Step-3 block (`FixApplied`, `FixSkipped`, `FixSummary`, `fix_violations`, `canonical_header_for`, `plan_status_fix`, `apply_fix`, `apply_status_fix`, `find_closing_fence`), delete `ViolationCode::OrphanCycleDir` (+ its `as_str` arm) and the unwired `check_orphan_cycles`; tidy now-unused imports (keep what `lenient_validate` uses).
4. `src/commands/pi/validate.rs`: delete `FixAppliedView`, `FixSkippedView`, `FixReportView`, `FixViolationView`, `ValidateFixView` and their tests; rename `ValidateNoFixView` → `ValidateView`; `run_validate_to_with_mode(project_root, mode, color, out) -> Result<i32>`.
5. Tests: delete `tests/validate_fix.rs`; in `tests/cmd_validate.rs` delete `run_repair_str`, the repair section and the three `--fix` tests, drop the bool args from `run_validate_str`, rename `cmd_validate_returns_one_when_violations_remain_no_fix` → `cmd_validate_returns_one_when_violations_remain`; delete `pi_repair_refuses_on_topic_branch` from `tests/cmd_pi_branch_alignment.rs`; delete the `OrphanCycleDir` assertion test in `tests/validate_checks.rs` (~:243-260); update `tests/ux_json.rs` and `tests/validate_aggregator.rs` for the new signature/rename; reword test-file comments that cite `validate_fix.rs`.
6. `examples/regen_docs.rs`: delete the `repair` run and `out.insert("repair", …)`; reword comments/commit messages that say "validate/repair demo" (keep the corrupted `grant-2026-jst` fixture — the `validate` capture needs it).
**Deliverables**: deleted `src/commands/pi/repair.rs`, `tests/validate_fix.rs`; `src/cli.rs` — `Command::Validate` unit variant, no `Command::Repair`; `src/commands/pi/validate.rs` — `ValidateView`, `run_validate_to_with_mode` without fix params; `src/validate.rs` — no Step-3 symbols, no `OrphanCycleDir`, no `check_orphan_cycles`; `examples/regen_docs.rs` — no `repair` capture
**Consistency Checks**: `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS); `cargo test --test help_smoke` (expected: PASS)
**Commit**: `feat(umbod-cli): remove umbod repair and validate --fix`

## Step 3: Scrub repair and remedy wording from source text
**Goal**: No string or doc comment in this leaf's regions suggests umbod repairs state.
**Implementation Logic**:
Apply the messaging rule (Gotchas) to: `validate.rs:717` → `"{label} is missing"`; `validate.rs:570` (drop the `git restore --staged` prescription; state the staged path and the tag that seals it); `validate.rs:650` (state that INTENT.md is staged on a topic branch, no remedy); `validate.rs` module doc `:1-60` and the `ViolationCode` doc comments (`:78-131`, `:295-299`, `:664-666`, `:697-700`) — describe detection only; `shared/mod.rs:67-81` `map_questions_error` → `"{err} (in {path})"`-style fact naming QUESTIONS.md, no command; doc comments `git_ops.rs:299-300,361-362` (drop `repair`, nine → eight), `commands/project.rs:66` (point at `list::ListView`), `ux/error.rs:60-61`, `ux/render/dispatch.rs:8`, `ux/render/json.rs:114` (payload without `fixed`), `state.rs:248,307` (state that topic/dirname equality is not checked today). No test asserts these strings; if one does, update it in this commit.
**Deliverables**: `src/validate.rs` — reworded messages at the three sites and detection-only docs; `src/commands/shared/mod.rs` — `map_questions_error` fact-only text; reworded doc comments in `git_ops.rs`, `project.rs`, `ux/error.rs`, `ux/render/dispatch.rs`, `ux/render/json.rs`, `state.rs`
**Consistency Checks**: `! git grep -nE "umbod repair|validate --fix|will be recreated|git restore|then 'umbod repair" -- src` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(umbod-cli): state violations as facts without repair advice`

## Step 4: Bring the docs in line
**Goal**: docs/cli.md, references and the semver policy describe the post-removal surface truthfully.
**Implementation Logic**:
`docs/cli.md`: `:41` (drop `repair` from the HEAD-gate list), `:57` (contents), `:66` ("Twenty-six commands"), `:81` (validate row: "Validate every topic (read-only; exit 1 on violations)"), delete `:82` repair row, `:170` (`E_VALIDATION` wording without `--fix`), `:185-187` (only `validate` is the exception), `:701-767` (heading "validate every topic", synopsis `umbod validate`, delete the `--fix` behaviour paragraph and Flags, exit codes 0 clean / 1 violations, orphan paragraph `:726-735` reduced to facts, `See also` without repair), delete the whole `### umbod repair` section `:769-798`, `:1305` (answer exit-2 row: name the malformed QUESTIONS.md, no command). `skills/umbod/references/umbod-patterns.md:308-309` (validate row reworded, repair row deleted). `skills/umbod/references/folder-spec.md:119` (remove the false "validate flags drift" claim — validate_detections restores a true one). `docs/semver-policy.md:21` (`feat!` bumps MINOR before 1.0, per `cliff.toml`). Then `cargo build --release && cargo run --example regen_docs -- --write` and commit the regenerated blocks with the prose.
**Deliverables**: `docs/cli.md` — no `### umbod repair`, validate section rewritten; `skills/umbod/references/umbod-patterns.md`; `skills/umbod/references/folder-spec.md`; `docs/semver-policy.md`
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS); `! git grep -nE "umbod repair|--fix|Twenty-seven" -- docs/cli.md ../../references` (expected: PASS)
**Commit**: `docs(umbod-cli): document validate as a pure detector`
