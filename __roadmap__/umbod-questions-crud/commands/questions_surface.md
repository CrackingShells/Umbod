# Questions read-only + answer verb

**Goal**: Split `umbod questions` into a read-only dashboard with combinable pattern filters and a `--show` pair/question/answer render axis, and add the new `umbod answer` mutation verb with all four modes and truthful transitions (plan D1, D2, D9, D10, D11, D12, D14). Merges the former read_command + answer_command leaves.
**Pre-conditions**:
- [ ] L1 merged: `grep -q "pub fn apply_mutation" ../../skills/umbod/scripts/umbod/src/questions.rs` and `grep -q "pub fn resolve_topic_pattern" ../../skills/umbod/scripts/umbod/src/matcher.rs` → PASS.
- [ ] `model_rebuild` already DELETED the old write branch (and with it the hardcoded `(open → answered)` and `transition: None`) — verified at L1 integration review: `! grep -q 'open → answered' skills/umbod/scripts/umbod/src/commands/shared/questions.rs`. So this leaf does NOT fix an existing lie; it wires the new `umbod answer` verb to report `MutationOutcome.from/to` truthfully from the start via `SummaryArgs.transition`.
- [ ] `grep -q "SUBCOMMANDS.len()," skills/umbod/scripts/umbod/tests/help_smoke.rs` shows the baseline is 22 (Step 4 bumps to 23; model_rebuild removed write flags, not subcommands).
**Success Gates**:
- ⬜ [static] `src/commands/shared/questions_view.rs` exists; `run_questions_to` signature is `(root, &args, mode, color, out)`.
- ⬜ [run] `--open`/`--answered`/`--all` exit 2 (retired); `-t/-i/--status/--show` combine; status matrix test proves each `--status` value shows exactly its own rows.
- ⬜ [run] `umbod answer` present (`help_smoke` 22→23) AND a real mutation test asserts file content + transition string (count bump is necessary-not-sufficient).
- ⬜ [run] `--show` 3-angle parity (single/across-filters/llm) on a fixture with ≥1 answered and ≥1 dismissed row; `--full` cards render answer body + dismissal reason.
**References**: Approved plan §CLI layer, §`--show`, §`fullread_to_document`; decisions D1/D2/D9/D10/D11/D12/D14. Canon card layout: `__canons__/wkas-output-ux/00-guidelines_v0.md:209-226`.

## Step 1: Extract the document builders into questions_view.rs
**Goal**: Move rendering out of the handler with tests staying green — a pure, reviewable move before any behaviour change.
**Implementation Logic**:
Move `DigestQuestionView`/`DigestRowView`/`TableRowView`/`QuestionsView`, `digest_to_document`, `table_to_document`, `fullread_to_document`, `parse_state`, and their ~20 in-module unit tests into `src/commands/shared/questions_view.rs`. `questions.rs` becomes handler-only. No behaviour change; assertion count unchanged.
**Deliverables**: `src/commands/shared/questions_view.rs` (view models + 3 document builders + tests); `src/commands/shared/questions.rs` (handler-only); `src/commands/shared/mod.rs` (`pub mod questions_view;`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && test -f src/commands/shared/questions_view.rs && cargo test --test cmd_questions 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `refactor(umbod-questions): extract questions_view module`

## Step 2: Rebuild questions as read-only with combinable filters
**Goal**: Replace the 12-positional read path with one args struct, 3-way status filtering, pattern `-t/-i`, and the `--show` render axis.
**Implementation Logic**:
Collapse params into `QuestionsReadArgs { topic_pattern, id_pattern, status, show, full }`. Rebuild the `Questions` clap variant: retire `--all`/`--open`/`--answered`; add `--topic/-t`, `--id/-i` (patterns via `matcher`), `--status open,answered,dismissed|all` (comma+repeatable, default open), `--show pair|question|answer` (default pair), keep `--full`. View resolution unchanged (bare→digest, any filter→table, `--full`→cards); `--show` counts as a filter. Table gains a `status` column via `Field::Outcome` (verbatim, uncoloured — NOT borrowed `TopicState`). Cards render answer body + dismissal reason (nested `Section`, `accent:None`); dismissed accent = `PiReviewed` gutter hue. `--show answer` on an open row renders `(no answer registered)`. Widen `TableRowView.status` to 3 values; add `dismissed_reason/date/by`. Machine faces byte-identical across `--show`.
**Deliverables**: `src/cli.rs` (`Questions` variant rebuilt), `src/commands/shared/questions.rs` (`QuestionsReadArgs`, `run_questions_to` collapsed), `src/commands/shared/questions_view.rs` (status column, `--show` narrowing, widened `TableRowView`), `src/main.rs` (Questions dispatch).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && ! ./target/release/umbod questions --open 2>/dev/null && ./target/release/umbod questions --status all --show answer >/dev/null` (expected: PASS)
**Commit**: `feat(umbod-questions): read-only dashboard with combinable filters and --show`

## Step 3: Add the umbod answer verb
**Goal**: A new PI mutation verb sharing the family grammar, reporting the true transition.
**Implementation Logic**:
Add `Command::Answer { topic, id, text, replace, add, dismiss, clear }` (`-t/--topic`, `-i/--id`, positional `TEXT`, bare-boolean modes) with the working-branch gate (`assert_head_on_working_branch`). New `src/commands/pi/answer.rs` on the `pi/inbox.rs` pattern: resolve topic via `resolve_topic_pattern` (ambiguity lists candidates), exact id, map mode → `Mutation`, call `apply_mutation`, render `MutationOutcome.from/to` through `SummaryArgs.transition` (human) and matching `details_json` — replacing the hardcoded `(open → answered)`. Replace vs add both report `answered → answered`, distinguished in `verb_object`. Handler-level refusals: TEXT required unless `--dismiss`/`--clear`; TEXT forbidden with `--clear`; nothing-to-replace; `--dismiss` on already-dismissed; `--clear` on fully-open. `map_questions_error` gets `AlreadyDismissed`/`NotOpen`/`NothingToClear` arms.
**Deliverables**: `src/cli.rs` (`Answer` variant), `src/commands/pi/answer.rs` (`run_answer`/`run_answer_to`), `src/commands/pi/mod.rs` (`pub mod answer;` + shim), `src/main.rs` (`Answer` arm), `src/commands/shared/mod.rs` (3 new `map_questions_error` arms).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && ./target/release/umbod answer --help >/dev/null` (expected: PASS)
**Commit**: `feat(umbod-answer): add answer verb with truthful transitions`

## Step 4: Tests for both sides
**Goal**: Repurpose the read tests, delete the vacuous conflict test, and add the answer suite plus the help-smoke bump.
**Implementation Logic**:
Rewrite `cmd_questions.rs` read tests to `QuestionsReadArgs`; move answered-filter tests to `--status answered`. **Delete** `cmd_questions_overwrite_append_conflict` (it would pass on clap's unrecognized-arg error — vacuous) and author its real successor in a new `tests/cmd_answer.rs`. New: status matrix (`[open,answered,dismissed]` each shows exactly its rows); `--show` 3-angle parity on a ≥1-answered+≥1-dismissed fixture; `--full` renders answer+reason; `cmd_answer` per-mode incl. `cmd_answer_fill_open_writes_signed_body` (content + transition), `--clear` dismissal-first, ambiguity lists candidates, off-main refusal, table-driven `Mutation×from-state` transition. Bump `help_smoke` `SUBCOMMANDS` +`"answer"` and 22→23, marked necessary-not-sufficient.
**Deliverables**: `tests/cmd_questions.rs` (rewritten reads + matrix + `--show` parity), `tests/cmd_answer.rs` (new), `tests/help_smoke.rs` (23).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test cmd_questions --test cmd_answer --test help_smoke 2>&1 | grep -q "test result: ok" && ! grep -q cmd_questions_overwrite_append_conflict tests/cmd_questions.rs` (expected: PASS)
**Commit**: `test(umbod-questions): read matrix, --show parity, answer suite`
