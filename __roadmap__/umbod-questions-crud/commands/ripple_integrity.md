# Ripple integrity: status + stall-brake

**Goal**: Close every place the third `dismissed` status changes meaning — the stall-brake correctness fix (primary), plus the dismissal signal, the `show.rs` schema, selection eligibility, and validate strike-drift detection (plan D5, D6, D13; ripple table). [V] specifically for the stall-brake fix.
**Pre-conditions**:
- [ ] L1 merged: `grep -q "pub fn apply_mutation" src/questions.rs`, `DismissActor` present.
- [ ] The hole is real: `grep -A2 "for q in live_qs" skills/umbod/scripts/umbod/src/state.rs | grep -q "is_open()"` → PASS.
- [ ] `grep -q "matches!(signal, SignalClass::Ambient | SignalClass::None)" skills/umbod/scripts/umbod/src/commands/llm/finish_cycle.rs` → PASS (duplicate partition still inline).
- [ ] `is_resolution_shaped` has zero production callers: `grep -rn "is_resolution_shaped()" src --include='*.rs' | grep -v "fn is_resolution_shaped"` → only test/doc references.
**Success Gates**:
- ⬜ [static] `detect_question_answered` keys off `answer.is_some()` on both sides, not `is_open()`; `update_stall_counter` reads `!signal.is_resolution_shaped()`.
- ⬜ [run] Named regression: a bare dismissal (either actor) is NOT classified `QuestionAnswered`; an agent `--withdraw` does not reset the stall counter.
- ⬜ [run] Dismissing the last open-hard question makes the topic `umbod next`-eligible (free-ripple proof).
- ⬜ [run] `validate` flags a hand-added `~~…~~` with no tombstone; `repair` leaves it byte-identical (detection-only). `show.rs` gains a `status` field; `QuestionPriority::label()` bypass retrofitted.
**References**: Approved plan §"Ripple — the silent-failure surface"; decisions D5/D6/D13. Sites: `src/state.rs:872-898`, `src/commands/llm/finish_cycle.rs:1117-1122`, `src/selection.rs:80-103`, `src/commands/pi/show.rs:69-82,548`, `src/validate.rs:226-235`.

## Step 1: Fix detect_question_answered and collapse the stall partition
**Goal**: Stop a dismissal being mistaken for an answer, and remove the duplicated resolution-partition.
**Implementation Logic**:
In `detect_question_answered` (`state.rs`), key the transition off `answer.is_some()` on both snapshot and live sides — its own comment already claims "answer is non-empty" but the code guards on `is_open()`, which under 3-way status lets a bare dismissal fall through and be reported as `QuestionAnswered` (resolution-shaped → resets the stall counter → an agent `--withdraw` defeats the brake). In `update_stall_counter` (`finish_cycle.rs`), replace the inline `matches!(signal, Ambient | None)` with `!signal.is_resolution_shaped()`, giving that predicate its first production caller so future variants route by construction. Fix the doc comment that reads as exhaustive.
**Deliverables**: `src/state.rs` (`detect_question_answered` re-keyed), `src/commands/llm/finish_cycle.rs` (`update_stall_counter` collapsed + comment).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && grep -q '!signal.is_resolution_shaped()' src/commands/llm/finish_cycle.rs` (expected: PASS)
**Commit**: `fix(umbod-fsm): dismissal is not an answer; collapse stall partition`

## Step 2: Dismissal signal, selection, show.rs, validate drift
**Goal**: The secondary, deterministically-gated ripple sites.
**Implementation Logic**:
Add `SignalClass::QuestionDismissed` + `detect_question_dismissed` firing only for `actor == Some(Pi)` (an agent withdrawal or unparseable actor is not a PI signal), wired into `classify_signal` as a peer to `QuestionAnswered`; add it to `is_resolution_shaped` so a PI dismissal resets the stall counter (the positive case). `count_open*`/`is_open_hard`/`topic_eligibility` need no code change (they compose over `is_open()`), but add a selection test proving the free ripple. Add a `status` field to `ShowQuestion` (`is_open: bool` goes lossy at 3 values) and retrofit the inline `QuestionPriority::label()` bypass at `show.rs:548`. Add a detection-only `validate` check + `ViolationCode` for strike/tombstone drift; `fix_violations`/`repair.rs` arms are no-ops (the `validate.rs:995` "never auto-rewrite QUESTIONS content" policy stands).
**Deliverables**: `src/state.rs` (`QuestionDismissed`, `detect_question_dismissed`, `is_resolution_shaped`), `src/commands/pi/show.rs` (`status` field, label retrofit), `src/validate.rs` (drift check + `ViolationCode`), `src/commands/pi/repair.rs` (no-op arm).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && grep -q "QuestionDismissed" src/state.rs` (expected: PASS)
**Commit**: `feat(umbod-fsm): PI dismissal signal, show status field, strike-drift lint`

## Step 3: Ripple tests
**Goal**: Pin the stall-brake and the free ripple with independent fixtures.
**Implementation Logic**:
`detect_question_answered_ignores_bare_dismissal`; `agent_withdraw_does_not_reset_stall_counter` (construct a topic mid-stall-count, agent `--withdraw` its open hard question, `finish-cycle --outcome open`, assert the counter increments); `pi_dismissal_resets_stall_counter`; `update_stall_counter` reset on `QuestionDismissed`; `topic_eligibility_dismissed_hard_question_is_eligible`; validate flags strike-without-tombstone and repair leaves it byte-identical; `show.rs --json` carries a 3-valued `status`.
**Deliverables**: `tests/` (`signal_classify.rs`/`state`/`selection_semantics.rs`/`validate_checks.rs`/`cmd_show.rs` additions).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test signal_classify --test selection_semantics --test validate_checks --test cmd_show 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-fsm): stall-brake, free-ripple, strike-drift regressions`
