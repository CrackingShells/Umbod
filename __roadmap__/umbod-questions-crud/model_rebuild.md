# Model rebuild: dismissal + apply_mutation

**Goal**: Strip the fragile `set_answer` raw-line mutation path and rebuild the question model behind one `apply_mutation` entry point that adds a third `dismissed` status, a single signature grammar, and truthful transition reporting (plan D1, D4–D8, D13, D15).
**Pre-conditions**:
- [ ] `sed -n '704p' skills/umbod/scripts/umbod/src/questions.rs | grep -q "pub fn set_answer"` → PASS (the symbol this leaf retires still exists).
- [ ] `sed -n '734p' skills/umbod/scripts/umbod/src/questions.rs | grep -q "AnswerMode::FillOpen"` → PASS (the FillOpen-gate trap premise holds).
- [ ] `grep -q "overwrite: bool" skills/umbod/scripts/umbod/src/cli.rs` → PASS (the write flags the strip deletes still exist).
**Success Gates**:
- ⬜ [run] `apply_mutation`, `QuestionStatus`, `Dismissal`, `DismissActor` exist; `cargo test --test questions_parser` green after rebuild.
- ⬜ [static] `grep -c '=> "dismissed"' skills/umbod/scripts/umbod/src/questions.rs` equals exactly 1 (the sole mint point in `QuestionStatus::label()`).
- ⬜ [static] `append_question` delegates: `sed -n '/pub fn append_question/,/^}/p' src/questions.rs | grep -q serialize_section`.
- ⬜ [run] Named regressions pass: FillOpen succeeds on a dismissed-but-unanswered question; no-`*dismissed:*`-line files parse byte-identically (backward-compat identity).
**References**: Approved plan `.claude/plans/this-is-a-session-peppy-snowglobe.md` §Design (library layer), decisions D1/D4/D5/D6/D7/D8/D13/D15. Current model: `skills/umbod/scripts/umbod/src/questions.rs`.

## Step 1: Strip the old mutation path
**Goal**: Delete `set_answer` and the command-layer write branch in one commit, leaving the library compiling and exactly two test binaries red, so the rebuild starts from a clean floor rather than editing fragile code in place.
**Implementation Logic**:
Delete `set_answer` and its raw-line scan helpers from `src/questions.rs`; delete the `--answer` write branch (`src/commands/shared/questions.rs:676-767`) and `StatusFilter`/`resolve_status_filter`. Remove the write-mode params from `run_questions`/`run_questions_to`. The library must still compile (`questions_parser.rs` and `cmd_questions.rs` will fail to compile because they import `set_answer`/`AnswerMode` and the old arity — that is the intended, located red). Do NOT delete the document builders or their tests. The pre-commit hook runs `umbod validate`, not `cargo test`, so the red commit lands cleanly.
**Deliverables**: `src/questions.rs` (minus `set_answer`, `AnswerMode` scan helpers); `src/commands/shared/questions.rs` (minus write branch, `StatusFilter`, `resolve_status_filter`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && cargo test --test questions_parser --test cmd_questions 2>&1 | grep -Eq "cannot find (function|type).*set_answer|unresolved import.*(set_answer|AnswerMode)" && [ "$(cargo test 2>&1 | grep -c 'test result: FAILED')" -eq 2 ]` (expected: PASS)
**Commit**: `refactor(umbod-questions): strip set_answer and the questions write branch`

## Step 2: Rebuild the model — status, dismissal, one signature grammar
**Goal**: Add the 3-way status model and the tombstone grammar, generalizing the existing signature composer rather than paralleling it.
**Implementation Logic**:
Add `enum QuestionStatus { Open, Answered, Dismissed }` with a single `label()` (the sole mint point, D15) and `Question::status()` implementing precedence dismissed > answered > open (D5). Add `enum DismissActor { Pi, Agent }` and `struct Dismissal { actor: Option<DismissActor>, body: String, date: Option<String> }`; add `dismissed: Option<Dismissal>` to `Question`. `is_open()` becomes `matches!(status(), Open)`; `is_open_hard()` composes unchanged (D6). Generalize `signed_body` to take an actor label and add `parse_signature_suffix` so the tombstone reader and the answer writer share one `— <actor>, <date>` grammar. Add `dismissed_re()` beside `asked_re`/`priority_re`, recognized in the pre-`*answer:*` slot, with a lenient fallback that yields `actor: None` (never `Pi`) on an unparseable suffix (D13). Strip an outermost exact `~~…~~` wrap from the parsed prompt (guard len ≥ 4) so a dismissed prompt containing inner `~~` round-trips.
**Deliverables**: `src/questions.rs`: `QuestionStatus` + `label()` + `status()`, `DismissActor`, `Dismissal`, `Question.dismissed`, generalized `signed_body`, `parse_signature_suffix`, `dismissed_re`, strike-stripping in the parser.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && grep -c '=> "dismissed"' src/questions.rs | grep -qx 1` (expected: PASS)
**Commit**: `feat(umbod-questions): add dismissed status, tombstone grammar, one signature composer`

## Step 3: Rebuild the writer — serialize_section + apply_mutation
**Goal**: Replace the deleted raw-line surgery with whole-section replacement behind one entry point that reports the true transition.
**Implementation Logic**:
Add `serialize_section(&Question) -> String` composing `## Q-NNN <prompt|~~prompt~~>` / `*asked:*` / `*priority:*` / `*dismissed:*` / `*answer:*` in that order. Re-express `append_question` on top of it (keeping its create-specific heading-seed, trailing-blank-line and atomic-rename logic). Add `apply_mutation(path, q_id, Mutation, MutationContext) -> QuestionsResult<MutationOutcome>` where `Mutation` = `Answer{mode,text}` / `Revise{prompt,priority}` / `Dismiss{reason,actor}` / `Clear`, and `MutationOutcome{id, from, to, detail}` carries the real from/to status. Locate the section via the reliable header→next-`## ` scan, parse, apply, replace the whole section. FillOpen gate tests `answer.is_some()`, NOT `is_open()` (the trap). `--clear` removes one terminal layer topmost-first (dismissal else answer). Empty dismiss/withdraw reason auto-fills per D3 (cycle from `MutationContext`). New `QuestionsError` variants: `AlreadyDismissed`, `NotOpen{current}`, `NothingToClear`.
**Deliverables**: `src/questions.rs`: `serialize_section`, `Mutation`, `MutationContext`, `MutationOutcome`, `apply_mutation`, `append_question` (delegating), new `QuestionsError` variants.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && sed -n '/pub fn append_question/,/^}/p' src/questions.rs | grep -q serialize_section` (expected: PASS)
**Commit**: `feat(umbod-questions): rebuild writer as serialize_section + apply_mutation`

## Step 4: Rewrite the parser/writer tests against the new API
**Goal**: Repurpose the standing tests to drive `apply_mutation` and pin the new invariants, turning the strip's red back to green.
**Implementation Logic**:
Rewrite `tests/questions_parser.rs`'s `set_answer_*` tests to drive `apply_mutation`, each asserting `MutationOutcome.from`/`to`. Add named tests: status precedence (dismissed>answered>open); tombstone parse + missing-line backward-compat identity; strike stripped when dismissed, inner `~~` round-trips, a legitimately `~~…~~`-wrapped prompt with no tombstone is flagged not eaten; one table-driven test over every `Mutation` × from-state asserting the transition; FillOpen succeeds on dismissed-but-unanswered; `--clear` removes dismissal-first when both layers present; `AlreadyDismissed`/`NothingToClear`/`NotOpen` error paths; empty-reason auto-fill wording for both actors; exact-match-only id resolution.
**Deliverables**: `tests/questions_parser.rs` (rewritten `apply_mutation` suite + new named cases).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test questions_parser 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-questions): drive apply_mutation, pin 3-way status invariants`
