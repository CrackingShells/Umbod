# Topic Match Ambiguous Unification

**Goal**: Collapse the two accidentally-divergent `map_topic_match_error` copies into one `From<TopicMatchError>` impl mapping `Ambiguous` to `E_REFUSED`, and correct the doc claim that recorded the divergence.
**Pre-conditions**:
- [ ] All four level-0 leaves merged
- [ ] Task worktree created from the integration branch tip, NOT from `main`
- [ ] Confirmed that `docs/cli.md` currently documents `umbod ask -t <ambiguous>` as exit 8 and `umbod answer` as exit 7
**Success Gates**:
- ⬜ `cargo test --test cmd_ask --test cmd_answer` passes, with both verbs asserting `Refused`/7 on an ambiguous pattern
- ⬜ Zero `fn map_topic_match_error` definitions remain in `src/`
- ⬜ `docs/cli.md` no longer claims exit 8 for an ambiguous `ask -t` pattern, and no longer cross-references the two verbs as deliberately different
- ⬜ `cargo run --example regen_docs -- --check` passes
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the exit-code contract; `src/paths.rs:46-54` — the architecture comment that cites this divergence as precedent

## Step 1: Assert one shared behaviour for both verbs
**Goal**: Pin the target contract before changing it, so the change is visible as a test diff.
**Implementation Logic**:
Add or tighten tests so `umbod ask -t <ambiguous-pattern>` and `umbod answer <ambiguous-pattern>` BOTH
assert `UmbodError::Refused` and exit 7, via the shared `common::expect_refused`.
The `answer` test should already pass; the `ask` test must FAIL, because `ask.rs:199` currently maps
`Ambiguous` to `InvalidArgument`/8. A test suite where both already pass means the divergence was
resolved elsewhere — stop and report that as a spec defect.
Also assert `NoMatch` maps to `NotFound`/4 for both verbs; that half already agrees and the test guards
against regressing it.
Search for any EXISTING test that asserts exit 8 for an ambiguous `ask -t`. If one exists it encodes the
old contract and must be updated in this same commit, not left to fail — note it in the Progress note so
the change of contract is traceable.
**Deliverables**: `tests/cmd_ask.rs` and `tests/cmd_answer.rs` — ambiguous-pattern and no-match cases for both verbs using the shared helpers
**Consistency Checks**: `cargo test --test cmd_ask --test cmd_answer` (expected: FAIL)
**Commit**: `test(llm): assert both ask and answer refuse an ambiguous topic pattern`

## Step 2: Replace both copies with one `From<TopicMatchError>`
**Goal**: One mapping, in the taxonomy module, with no per-caller copy left.
**Implementation Logic**:
Delete `fn map_topic_match_error` from BOTH `src/commands/llm/ask.rs:199` and
`src/commands/pi/answer.rs:227`, and add `impl From<TopicMatchError> for UmbodError` in
`src/ux/error.rs` beside the level-0 impls: `NoMatch` to `UmbodError::NotFound`, `Ambiguous` to
`UmbodError::Refused`.
Use `err.to_string()` for both messages rather than hand-formatting. `answer.rs`'s version already does
this and its doc comment explains why: `TopicMatchError`'s own `Display` already lists the pattern and
every candidate, so hand-formatting in `ask.rs` duplicates that and can drift from it.
WHY this is now safe as a blanket impl, when `paths.rs` argues against them: the bar for a blanket
`From` is that every variant is context-complete and has one sensible category regardless of caller —
which is exactly what unifying `Ambiguous` establishes. Before this step the type genuinely had two
policies; after it, it has one.
Convert the `enumerate_topics` sites in `ask.rs` (near 143) and `answer.rs` (near 153) to
`.map_err(UmbodError::from)?`, and adopt `open_repo_on_working_branch` for `answer.rs`'s guard preamble
(near 149) — one of the nine strict guard sites, and this leaf owns the file.
`ask.rs` also has `resolve_topic()` (near 167) doing glob matching and already returning typed errors.
Leave its matching behaviour alone; only its error construction may route through the new impl.
**Deliverables**: `src/ux/error.rs` — `impl From<TopicMatchError> for UmbodError`; `src/commands/llm/ask.rs` and `src/commands/pi/answer.rs` — both private mappers deleted, `enumerate_topics` converted, `answer.rs` guard adopted
**Consistency Checks**: `cargo test --test cmd_ask --test cmd_answer` (expected: PASS)
**Commit**: `fix(ux): unify ambiguous topic-pattern refusal on E_REFUSED`

## Step 3: Correct the documented contract in its own commit
**Goal**: Make `docs/cli.md` describe the unified behaviour, as a separately reviewable change.
**Implementation Logic**:
Update the `umbod ask` Exit-codes list so an ambiguous `-t` pattern is documented as `7 (E_REFUSED)`
rather than `8 (E_ARGUMENT)`, and remove the cross-reference that presents the two verbs as
deliberately different (near `docs/cli.md:1273` and `1707-1709`; locate by text, not line).
This is a SEPARATE commit from Step 2 on purpose. It changes the exit code a working invocation returns
today, and `docs/cli.md:266` tells scripts to branch on these codes — so it must be reviewable on its
own rather than buried among mechanical edits.
Edit the `**Exit codes**:` prose directly. Only `**Examples**:` blocks are generated by `regen_docs`.
Then run `regen_docs --check` against a freshly built release binary: if the unified error changed any
captured stderr text, the check fails and the examples need regenerating with `--write`.
Do NOT also correct the other 13 doc claims here — those belong to `docs_exit_code_accuracy` at the next
depth, and mixing them would blur what this contract change actually was.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — `umbod ask` ambiguous-pattern claim changed to `7 (E_REFUSED)`, stale cross-reference removed
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): document the unified E_REFUSED for ambiguous topic patterns`

## Step 4: Confirm no regression
**Goal**: Prove the contract change did not disturb the wider suite.
**Implementation Logic**:
Run the full suite. Pay attention to `cmd_asks_next`, `questions_parser` and `render_golden`, which
exercise the ask/answer paths indirectly and may assert on error text.
Confirm zero `fn map_topic_match_error` definitions remain crate-wide.
**Deliverables**: none (verification only); Progress note confirming the crate-wide mapper count is zero
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(llm): verify the ambiguous-pattern unification leaves the suite green`
