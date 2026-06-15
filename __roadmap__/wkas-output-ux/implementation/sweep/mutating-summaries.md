# 13 mutating-command summaries

**Goal**: Replace the `✓`-prefixed success line of every mutating command with the canon form — a green left-gutter `▏` (Severity::Ok) + the summary, with state transitions coloured — routed through ONE shared success formatter; the `--json` OkEnvelope stays byte-stable.
**Pre-conditions**:
- [ ] `show`/`status` leaves done (`Field::Severity`, `Field::State`, gutter rendering exist).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ NO `✓` (or any retired glyph) in ANY command's success output. `COLGREP_BYPASS=1 grep -rn '✓' src/commands src/ux` returns only test-assertions-of-absence (or nothing).
- ⬜ Mutating `--json` success envelope UNCHANGED: single-line compact `{"ok":true,"command":..,"topic":..,"details":..}` (and `for_global` variant) — every mutating-command JSON test stays green.
- ⬜ Human success = green gutter `▏` + `<verb object>: <details>`; for state-change commands (`pause`/`resume`/`reopen`/`close`/`priority`/`ack`) the `from → to` is coloured by state (via `Field::State`/`paint_state`); `→` allowed; no `✓`.
- ⬜ `--format llm` success = terse plain `<verb object>: <details>` (no gutter/colour).
- ⬜ All 13 mutating commands emit success through the ONE shared formatter (no hand-rolled `✓` lines remain in `ask`/`begin-cycle`/`finish-cycle`/`abort-cycle`/`inbox-ack`).
- ⬜ No new `#[allow(...)]`; suppression scan stays EMPTY.
**References**: Central formatter `src/ux/json.rs::render_summary` (+ `OkEnvelope`, `from_to_value`). Commands via it: init, priority, state_change (pause/resume/reopen/close), ack, inbox, questions-write. Hand-rolled `✓`: `src/commands/llm/{ask,begin_cycle,finish_cycle,abort_cycle,inbox_ack}.rs`. Pattern for transitions: `src/commands/pi/status.rs` (`Field::State`). Canon `__canons__/wkas-output-ux/` (Ch.4 markers: `✓` retired, success = green gutter; only `→` allowed).

## Step 1: render_summary → canon human form (green gutter, no ✓)
**Goal**: Make the shared formatter mode/colour-aware and drop the `✓`.
**Implementation Logic**:
Change `render_summary` to take `mode: OutputMode` + `color: &ColorConfig` (replacing `json: bool`). Json → `OkEnvelope`/`for_global` single-line (UNCHANGED). Human → a green gutter `▏` (via `paint_accent_glyph(Field::Severity{severity:Ok,..})` or the gutter helper) + `"<verb object>: <details_human>"`, NO `✓`. Llm → plain `"<verb object>: <details_human>"`. Update render_summary's unit tests and the commands already calling it (init, priority, state_change, ack, inbox, questions-write) to pass `mode`+`color` and to assert the new human form. WHY: one canon success formatter; the envelope contract is untouched.
**Deliverables**: `src/ux/json.rs` — `render_summary(command, topic, verb_object, details_human, details_json, mode, color)`; updated callers; updated tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render mutating success via green gutter, drop the checkmark`

## Step 2: colour state transitions in the summary
**Goal**: Colour `from → to` by state for the state-change/ack/priority commands.
**Implementation Logic**:
Let state-change commands supply the transition as typed values so the human summary colours `from` and `to` (states via `paint_state`; priority via `Field::Priority`) with a dim `→` between. Implement by having `render_summary` accept an optional typed transition (e.g. `Option<(Field, Field)>`) OR by those commands building a small `Document` (accent `Severity::Ok`) with a `KeyValues`/transition the `HumanRenderer` colours. Keep the JSON `from_to_value` details identical. Update the affected tests to the coloured form (assert the state words + `→`, no `✓`). WHY: the canon carries transitions by colour+word.
**Deliverables**: transition colouring in `src/commands/pi/state_change.rs` (+ `priority.rs`, `ack.rs`) via the shared formatter; updated tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `feat(wkas-output-ux): colour state transitions in mutating summaries`

## Step 3: route the hand-rolled ✓ commands through the shared formatter
**Goal**: Eliminate the bespoke `✓` lines in the LLM mutating commands.
**Implementation Logic**:
Convert `src/commands/llm/{ask,begin_cycle,finish_cycle,abort_cycle,inbox_ack}.rs` to emit their success via the shared `render_summary` (canon human form + unchanged envelope) instead of hand-rolled `✓ …` strings. Preserve each command's `verb object` + details content (e.g. `ask: Q-NNN (priority) appended to topic '<slug>'`) so only the leading glyph/colour changes. Update their tests — including the test-locked `ask` success string in `tests/cmd_ask.rs` — to the canon form (this glyph retirement is the ratified round-0 decision). WHY: one success formatter for all 13; no stray `✓`.
**Deliverables**: updated `ask.rs`/`begin_cycle.rs`/`finish_cycle.rs`/`abort_cycle.rs`/`inbox_ack.rs`; updated tests incl. `cmd_ask.rs`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): route LLM mutating commands through the shared success formatter`

## Step 4: Lint + glyph/suppression sweep
**Goal**: Confirm no `✓`/retired glyph and no suppressions remain; clean tree.
**Implementation Logic**:
Grep-confirm no `✓ ✗ ⚠ ⏸ 🔒` in any production success path; confirm the `#[allow(dead_code)]/#[allow(unused_imports)]` scan over `src/commands`+`src/ux` is EMPTY; resolve any clippy without adding suppressions. WHY: close the leaf clean.
**Deliverables**: clean `cargo clippy -- -D warnings`; documented grep results.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): confirm mutating summaries are glyph-free and lint-clean`
