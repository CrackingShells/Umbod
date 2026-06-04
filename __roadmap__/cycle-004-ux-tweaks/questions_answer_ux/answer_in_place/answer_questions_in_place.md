# Answer questions in place

**Goal**: Let the PI answer a question via `wkas questions --topic <t> --id <Q-NNN> --answer "..."` — atomic block edit with refuse/`--overwrite`/`--append` policy and auto-signature (Part B of the approved plan).
**Pre-conditions**:
- [ ] `consolidate_questions_dashboard.md` is done (unified `wkas questions` command exists)
- [ ] `cargo test --release` green
**Success Gates**:
- ⬜ fill-open writes the block; re-run refused; `--overwrite` replaces; `--append` adds a signed line `[run]`
- ⬜ written answer carries `— PI, <UTC date>` `[run]`
- ⬜ malformed QUESTIONS.md → `E_SCHEMA` + validate/repair hint; unknown id → `E_NOTFOUND`; off `main` → `E_REFUSED`; `--overwrite`+`--append` → `E_ARGUMENT` `[run]`
- ⬜ multi-line `--append` round-trips through `parse_questions` `[run]`
- ⬜ `docs/cli.md` documents the write mode; `folder-spec.md` §2/§6 updated; suite green `[static/run]`
**References**: [R01 questions.rs append_question](../../../../skills/working-async/scripts/wkas/src/questions.rs) — atomic temp+rename + parse model to mirror; [R02 inbox.rs](../../../../skills/working-async/scripts/wkas/src/commands/pi/inbox.rs) — `assert_head_on_main` gate + `render_summary` pattern; [R03 ux/error.rs](../../../../skills/working-async/scripts/wkas/src/ux/error.rs) — `WkasError` taxonomy for the error mapping; [R04 docs/cli.md](../../../../skills/working-async/scripts/wkas/docs/cli.md) — §questions to extend with write mode

## Step 1: Failing unit tests for set_answer
**Goal**: Capture the writer's contract as executable unit tests before implementing it.
**Implementation Logic**:
In `tests/questions_parser.rs`, add tests exercising a not-yet-existing `questions::set_answer`: `set_answer_fills_open`, `set_answer_refuses_answered_without_mode` (expects an `AlreadyAnswered` error), `set_answer_overwrite_replaces`, `set_answer_append_concatenates_and_reparses`, `set_answer_unknown_id_errors`, `set_answer_stamps_pi_signature`. Pass a fixed `today` string (e.g. `"2026-06-04"`) so assertions are deterministic. The append test must re-run `parse_questions` on the result and assert the combined multi-line answer parses back intact.
**Deliverables**: `skills/working-async/scripts/wkas/tests/questions_parser.rs` (six `set_answer_*` test fns + a fixed-date helper).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test questions_parser 2>&1 | grep -E "error\[|cannot find|test result: FAILED"` (expected: FAIL)
**Commit**: `test(wkas): add set_answer unit tests`

## Step 2: Implement set_answer + AnswerMode in questions.rs
**Goal**: Add the targeted in-place answer writer that the tests demand.
**Implementation Logic**:
Add `pub enum AnswerMode { FillOpen, Overwrite, Append }` (annotate EXHAUSTIVE) and `QuestionsError::{AlreadyAnswered { path, id }, QuestionNotFound { path, id }}`. Implement `pub fn set_answer(path, q_id, text, mode, today) -> QuestionsResult<()>`: (1) parse-first gate via `parse_questions` to validate the whole file and locate the target Q + its open/answered state — refuse with `AlreadyAnswered` when answered unless mode is `Overwrite`/`Append`; `QuestionNotFound` when absent; (2) raw-line re-scan to find the `## Q-NNN` header and its `*answer:*` block (`debug_assert` the block is found — Step-1 parse already guaranteed it); (3) compose `"<text> — PI, <today>"`, replacing the block (`FillOpen`/`Overwrite`) or appending below the existing body on a new line (`Append`); (4) atomic temp-`.QUESTIONS.md.tmp` + `fs::rename`, mirroring `append_question`.
**Deliverables**: `skills/working-async/scripts/wkas/src/questions.rs` (`AnswerMode`, `set_answer`, a signature-formatting helper, `QuestionsError::AlreadyAnswered`, `QuestionsError::QuestionNotFound`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test questions_parser 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): add set_answer in-place QUESTIONS.md writer`

## Step 3: CLI surface + error mapping
**Goal**: Expose the write flags on `wkas questions` and map writer errors to the stable taxonomy.
**Implementation Logic**:
Extend the `Questions` variant in `cli.rs` with `id: Option<String>`, `answer: Option<String>`, `overwrite: bool`, `append: bool`; clap constraints: `--answer` `requires` `--topic` and `--id`; `--overwrite` `conflicts_with` `--append`; `--overwrite`/`--append` each `requires("answer")`. Thread the new fields through `main.rs` dispatch and the `commands::shared::questions` shim (widen its signature; resolve the worktree root for the write path like `inbox`). Add a `QuestionsError → WkasError` mapping helper: malformed parser variants → `SchemaInvalid` carrying the strict message + "run `wkas validate <t>` / `wkas repair <t>`" hint; `Io` → `IoError`; `AlreadyAnswered` → `Refused`; `QuestionNotFound` → `NotFound`.
**Deliverables**: `skills/working-async/scripts/wkas/src/cli.rs` (Questions write flags + clap rules), `src/main.rs` (dispatch), `src/commands/shared/mod.rs` (widened shim), error-mapping helper.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo build --release 2>&1 | grep -E "^error" | head` (expected: PASS)
**Commit**: `feat(wkas): add questions --answer CLI surface`

## Step 4: Write-mode handler + integration matrix
**Goal**: Wire the handler and prove the full error/behavior matrix end-to-end.
**Implementation Logic**:
In `commands/shared/questions.rs`, when `answer.is_some()` take the write branch before any read rendering: `git_ops::assert_head_on_main`; `topics::enumerate_topics` + `find_topic`; validate the `--id` shape (else `InvalidArgument`); reject empty `--answer` text; map `(overwrite, append, current-state)` → `AnswerMode`; call `questions::set_answer` (mapping errors via the Step-3 helper); emit a success summary via `ux::json::render_summary` (mirror `inbox.rs:106`) reporting topic, Q-id, and open→answered. No commit — wake detects the filled answer via content-hash. Add integration tests in `tests/cmd_questions.rs` covering the Error-handling table: fill-open, refuse-when-answered, `--overwrite`, `--append`, off-`main` refusal, unknown id, malformed→`E_SCHEMA`, and `--overwrite`+`--append` arg conflict.
**Deliverables**: `skills/working-async/scripts/wkas/src/commands/shared/questions.rs` (write branch), `tests/cmd_questions.rs` (answer-path test matrix).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test cmd_questions 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `feat(wkas): wire questions --answer handler with main-branch gate`

## Step 5: Docs + regression sweep
**Goal**: Document the write mode and confirm the crate is green and lint-clean.
**Implementation Logic**:
In `docs/cli.md`, add the write-mode synopsis/flags/exit-codes/examples to the `### wkas questions` section. In `references/folder-spec.md`, update §2 (line 82) and §6 (243-245): the PI now answers via `wkas questions --answer`, with hand-editing as the documented fallback. Note the answer capability in the `references/wkas-patterns.md` quick-ref. Then run the full suite + clippy.
**Deliverables**: `skills/working-async/scripts/wkas/docs/cli.md`, `skills/working-async/references/folder-spec.md`, `skills/working-async/references/wkas-patterns.md`.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep "test result: ok" && cargo clippy --all-targets --release -- -D warnings` (expected: PASS)
**Commit**: `docs(wkas): document questions --answer; update folder-spec PI flow`
