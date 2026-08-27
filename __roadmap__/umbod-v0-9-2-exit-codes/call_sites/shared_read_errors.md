# Shared Read Errors

**Goal**: Type the untyped sites in the shared read/signal paths, including the `umbod questions` read path that bypasses the mapping helper its sibling commands already use.
**Pre-conditions**:
- [ ] All four level-0 leaves merged; `From<TopicsError>`, `shared::find_topic` and `open_repo_on_working_branch` are available
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_questions --test cmd_log_search --test cmd_inbox_ack --test cmd_inbox` passes with exit-code assertions
- ⬜ `umbod questions` against a malformed `QUESTIONS.md` returns `E_SCHEMA` (2), not `E_INTERNAL`
- ⬜ Zero `fn find_topic` definitions remain anywhere in `src/` after this leaf and its siblings
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the unlocalized `umbod questions` finding, now pinned to `shared/questions.rs:169`

## Step 1: Assert the documented exit codes
**Goal**: Pin the read-path failures, including the one R01 could not localize.
**Implementation Logic**:
Conditions: `umbod questions` against a malformed `QUESTIONS.md` (SchemaInvalid/2, from
`shared/questions.rs:169` inside `build_digest_row`); `enumerate_topics` failures in
`shared/questions.rs` (near 380 and 411), `shared/log.rs` (near 231), `inbox_ack.rs` (near 182),
`inbox.rs` (near 85); unknown topic slug in `log.rs` (near 237), `inbox_ack.rs` (near 412) and
`inbox.rs` (near 124) — all NotFound/4; cycle not found in `log.rs` (near 282, NotFound/4); unmatched
INBOX item ids in `inbox_ack.rs` (near 512, NotFound/4); "repository has no workdir" in
`inbox_ack.rs` (near 608, Refused/7).
R01 could not pin the `questions` finding and left it as a hand-off question. It is
`shared/questions.rs:169`: `build_digest_row` calls `parse_questions(...).with_context(...)?`, discarding
a typed `QuestionsError`, while `ask.rs:306` and `answer.rs:200` route the identical error through
`crate::commands::shared::map_questions_error`. So the answer to R01's question is: it is an oversight,
not an intentional difference.
**Deliverables**: `tests/cmd_questions.rs`, `tests/cmd_log_search.rs`, `tests/cmd_inbox_ack.rs`, `tests/cmd_inbox.rs` — `#[test]` per condition using the shared `common::expect_*` helpers. Name the malformed-QUESTIONS.md case EXACTLY `questions_malformed_is_schema_invalid`: step 2's consistency check filters on that name, because the whole `cmd_questions` binary cannot go green until step 3 also converts the `enumerate_topics` sites in the same file.
**Consistency Checks**: `cargo test --test cmd_questions --test cmd_log_search --test cmd_inbox_ack` (expected: FAIL)
**Commit**: `test(shared): assert documented exit codes on the shared read and signal paths`

## Step 2: Route the questions read path through the existing mapper
**Goal**: Make `umbod questions` classify `QuestionsError` the way `ask` and `answer` already do.
**Implementation Logic**:
In `src/commands/shared/questions.rs`, replace `build_digest_row`'s
`parse_questions(&topic.questions_path).with_context(...)?` with
`.map_err(|e| map_questions_error(&topic.slug, e))?`, reusing the helper already defined in the same
module tree at `shared/mod.rs:36`.
Do NOT rewrite `map_questions_error` or convert it into a `From` impl. It takes the topic slug as a
second argument because `QuestionsError` does not carry it and the helper's message includes a
`umbod validate <topic>` / `umbod repair <topic>` remediation hint. `From::from`'s single argument
cannot carry that context — a plain function is the correct tool here and both design reviews agreed.
Check whether the other two `parse_questions` call sites in this file need the same treatment, and
whether dropping `.with_context(...)` loses diagnostic detail the mapper does not supply.
**Deliverables**: `src/commands/shared/questions.rs` — `build_digest_row` routing through `map_questions_error`
**Consistency Checks**: `cargo test --test cmd_questions questions_malformed_is_schema_invalid` (expected: PASS)
**Commit**: `fix(shared): map questions read failures through map_questions_error`

## Step 3: Adopt the seams and type the remaining sites
**Goal**: Convert the enumeration, lookup and refusal sites across all four files.
**Implementation Logic**:
Convert every `enumerate_topics` site in this leaf's files to `.map_err(UmbodError::from)?` — explicitly,
never a bare `?`.
Delete the private `fn find_topic` in `inbox_ack.rs` (near 412) and `inbox.rs` (near 124), and the
inlined equivalent in `log.rs` (near 237); call `crate::commands::shared::find_topic` in all three.
Convert `log.rs`'s cycle-not-found (near 282) and `inbox_ack.rs`'s unmatched-item-ids (near 512) to
`UmbodError::NotFound`, and `inbox_ack.rs`'s no-workdir guard (near 608) to `UmbodError::Refused`. The
no-workdir site is an ADDITION to R01's inventory, found during verification — R01 does not list it.
Adopt `open_repo_on_working_branch` for `inbox.rs`'s guard preamble (near 81); it is one of the nine
strict guard sites and this leaf owns the file.
Keep `inbox_ack.rs:512`'s "INBOX left untouched" clause. It tells the user no partial write occurred,
which is the actionable half of that message.
**Deliverables**: `src/commands/shared/{questions,log}.rs`, `src/commands/llm/inbox_ack.rs`, `src/commands/pi/inbox.rs` — private lookups removed and `shared::find_topic` adopted, `enumerate_topics` converted, NotFound/Refused sites typed, `inbox.rs` guard adopted
**Consistency Checks**: `cargo test --test cmd_log_search --test cmd_inbox_ack --test cmd_inbox` (expected: PASS)
**Commit**: `fix(shared): map shared read lookup and refusal paths to their documented codes`

## Step 4: Sweep and confirm no regression
**Goal**: Account for survivors and confirm zero private lookups remain crate-wide.
**Implementation Logic**:
Sweep this leaf's four files and justify each survivor.
Then run `colgrep -e "fn find_topic" src/` across the whole crate. If any sibling leaf has already
merged, the count should be dropping toward zero; report the current count in the Progress note so the
coordinator's level-1 integration check has a number to work from. Do not edit a sibling's file to
reach zero.
Run the full suite.
**Deliverables**: none (verification only); Progress note with the survivor list and the crate-wide `fn find_topic` count
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(shared): account for remaining internal-only error sites on shared paths`
