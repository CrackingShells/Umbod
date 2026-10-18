# Begin Cycle Gates

**Goal**: `begin-cycle` opens a fresh cycle only for a topic in `active` or `pi-reviewed` with no open hard question, refusing before any cycle-dir, WORKLOG, snapshot or STATUS mutation; `--resume` of an Open cycle is unaffected.
**Pre-conditions**:
- [ ] Level 1 merged; task branch cut from the integration tip; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign Gotchas and `hardening/README.md` Gotchas (fixture chaining rule, region ownership) read in full
**Success Gates**:
- ⬜ For each of `needs-pi-review`, `paused`, `stalled`, `closed` and legacy `blocked`: `begin-cycle` returns `E_REFUSED`, no new cycle dir, no new `refs/umbod/snapshots/...` ref, STATUS.md unchanged
- ⬜ An open hard question refuses a fresh begin; `--resume` of an Open cycle succeeds with an open hard question and with an uncommitted `needs-pi-review` STATUS
- ⬜ The refusal text names the state (and hard-question ids) only — no umbod command, no flag (`! git grep -n "run \`umbod" -- src/commands/llm/begin_cycle.rs`)
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED` (including every fixture the gate broke); clippy no new warning; `regen_docs -- --check` passes
**References**: `src/commands/llm/begin_cycle.rs` step order `:138-345` (`create_cycle_dir` `:273`, STATUS re-parse `:330-361`); `src/selection.rs:80` `topic_eligibility` (rules to mirror, NOT its reason strings); `src/state.rs:138-192` `can_transition`; `tests/cmd_begin_cycle.rs:240`, `tests/worklog_inplace.rs:296-301`; R02 `faults/s6c_begin_gates.sh`

## Step 1: Pin the gate
**Goal**: Red tests for the missing state and hard-question gates.
**Implementation Logic**:
Invert `tests/cmd_begin_cycle.rs:240` `cmd_begin_cycle_proceeds_on_paused_topic` into `cmd_begin_cycle_refuses_paused_topic` (its comment anticipated this). New file `tests/begin_gates.rs`: one test per non-eligible state asserting the first Success Gate (no dir, no snapshot ref, STATUS bytes unchanged); `begin_refuses_open_hard_question` (soft questions do NOT refuse); `begin_resume_bypasses_gate_with_hard_question`; `begin_resume_bypasses_gate_with_uncommitted_needs_pi_review`.
**Deliverables**: `tests/cmd_begin_cycle.rs` — `cmd_begin_cycle_refuses_paused_topic`; `tests/begin_gates.rs` — `begin_refuses_needs_pi_review`, `begin_refuses_paused`, `begin_refuses_stalled`, `begin_refuses_closed`, `begin_refuses_legacy_blocked`, `begin_refuses_open_hard_question`, `begin_allows_open_soft_question`, `begin_resume_bypasses_gate_with_hard_question`, `begin_resume_bypasses_gate_with_uncommitted_needs_pi_review`
**Consistency Checks**: `cargo test --test begin_gates` (expected: FAIL)
**Commit**: `test(begin-cycle): pin state and hard-question gates`

## Step 2: Gate the fresh path after the sync, before any cycle write
**Goal**: Refuse non-eligible topics before `create_cycle_dir`.
**Implementation Logic**:
In `run_begin_cycle_as`, after checkout + PI-branch sync and after orphan handling decides this is a FRESH cycle (no Open cycle being resumed), hoist the STATUS re-parse (`:330-333`) to before `create_cycle_dir` (`:273`), build a fresh `Topic { status, ..resolved.clone() }`, and refuse with `UmbodError::Refused` unless state ∈ {`Active`, `PiReviewed`} (`// EXHAUSTIVE:` match over `TopicState`) and `state::count_open_hard_questions(&topic.root)` is 0. Text: `"topic {slug} is {state}; begin-cycle starts a cycle only from active or pi-reviewed"` / `"topic {slug} has open hard question(s): Q-001, Q-004"`. The checkout and sync may already have happened when the gate refuses — document that in the function doc. The later `pi-reviewed → active` consumption reuses the hoisted parse.
**Deliverables**: `src/commands/llm/begin_cycle.rs` — `fn fresh_cycle_gate(topic: &Topic) -> Result<(), UmbodError>`, hoisted STATUS parse, gate call before `create_cycle_dir`
**Consistency Checks**: `cargo test --test begin_gates` (expected: PASS); `cargo test --test cmd_begin_cycle` (expected: PASS)
**Commit**: `fix(begin-cycle): refuse to start a cycle from a non-eligible state`

## Step 3: Repair the fixtures the gate breaks
**Goal**: Every pre-existing test that chained cycles without an ack passes for the right reason.
**Implementation Logic**:
Run the full suite; for each failure caused by the new gate (expected in `tests/cmd_finish_cycle.rs`, `tests/worklog_inplace.rs`, `tests/cycle_lifecycle.rs`, `tests/cmd_next_begin_flow.rs`, `tests/e2e/*.sh`), insert the protocol step that was skipped (`ack` between cycles) or switch the fixture to `review_cadence: on-milestones` when the test is about something else. Never weaken an assertion to make it pass; list every touched test in the report.
**Deliverables**: updated fixtures in the failing test files (listed in the report)
**Consistency Checks**: `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `test(begin-cycle): ack between chained cycles in fixtures`

## Step 4: Reconcile the docs with the gate
**Goal**: The three docs that disagreed now say the same thing.
**Implementation Logic**:
docs/cli.md begin-cycle (`:1451-1453,1498`: the gate refuses on HARD open questions only, plus the state rule), `skills/umbod/references/cycle-protocol.md:105-125` (begin-cycle enforces the same eligibility `next` uses), `skills/umbod/references/folder-spec.md` §4-5 gate wording; regenerate.
**Deliverables**: `docs/cli.md` begin-cycle gate prose; `skills/umbod/references/cycle-protocol.md`; `skills/umbod/references/folder-spec.md`
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(begin-cycle): document the state and hard-question gate`
