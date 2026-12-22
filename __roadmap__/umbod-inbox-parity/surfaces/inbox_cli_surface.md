# umbod inbox parity with answer

**Goal**: Give `umbod inbox` the `umbod answer` grammar (`-t PATTERN`, positional `TEXT`, `-i KEY`, `--add` / `--replace` / `--remove`) over `src/inbox.rs`, keeping `<topic> --append` as a hidden legacy shape. Verifier: yes (fidelity to `answer`'s grammar; silently ignored flags).
**Pre-conditions**:
- [x] `grep -q "pub fn edit" skills/umbod/scripts/umbod/src/inbox.rs && grep -q "pub fn append_new" skills/umbod/scripts/umbod/src/inbox.rs` → PASS (`inbox_model` merged).
- [x] `grep -q "answer_mode" skills/umbod/scripts/umbod/src/cli.rs` → PASS (the grammar precedent to mirror exists).
**Success Gates**:
- ✅ [run] `cd skills/umbod/scripts/umbod && cargo test 2>&1 | grep "^test result" | grep -v " 0 failed"` prints nothing.
- ✅ [static] `! grep -nE -- "--overwrite|resolve_write|InboxWrite" skills/umbod/scripts/umbod/src/cli.rs skills/umbod/scripts/umbod/src/main.rs skills/umbod/scripts/umbod/src/commands/pi/inbox.rs` (the unreleased first-draft surface is gone).
- ✅ [static] `! git diff claude/goofy-mendel-2711c0...HEAD | grep -q "^+.*fn confirm_"` (the leaf adds no confirm scaffolding; `tests/cmd_discover.rs` has unrelated `confirm_*` tests for `discover --confirm`).
- ✅ [report] G3–G6 each shown going red under their named mutation, then green; the report lists which existing tests each guard was refactored from and which were deleted.
**References**: Approved plan §"Target behaviour", §"L2a", §"Test plan" (G3–G6, Culled). Precedent to mirror: `src/cli.rs` `Command::Answer` and `Command::Ask` (`answer_mode`, `ask_mutation_mode`, `requires`), `src/commands/pi/answer.rs` (`run_answer_to`: arg-shape refusals before I/O, `open_repo_on_working_branch`, `resolve_topic_pattern_in_project`, `canonicalize_q_id`, `render_summary` with an injected writer). Model API: `src/inbox.rs` (`append_new`, `edit`, `Edit`, `canonicalize_id` in `src/matcher.rs`).

## Step 1: CLI shape and dispatch
**Goal**: clap enforces the rules wherever it can, and the dispatcher handles only the legacy shape.
**Implementation Logic**:
Replace the `Command::Inbox` fields with:
- `text: Option<String>` (positional);
- `-t/--topic: Option<String>`;
- `-i/--id: Option<String>` with `requires = "inbox_mode"`;
- `--add`, `--replace`, `--remove`: bare booleans in group `inbox_mode`, each `requires = "id"`;
- `--re-cycle: Option<u32>`, `conflicts_with_all = ["add", "remove"]`;
- hidden `-a/--append: Option<String>`, `conflicts_with_all = ["id", "add", "replace", "remove"]`.

Update `about`/`long_about` in the style of `answer`'s. In `main.rs`:
- **Legacy shape:** `--append` present means the topic is `-t`, or else the positional; the text is the `--append` value. Print one deprecation line on stderr naming the new form; reuse an existing notice helper in `src/ux` if there is one, otherwise `eprintln!`.
- **Otherwise:** `-t` is required (`InvalidArgument`) and the text is the positional.

Arg-shape refusals run before any I/O, in the handler:
- TEXT is required unless `--remove`, and forbidden with `--remove`;
- empty or whitespace-only TEXT is refused.
**Deliverables**: `src/cli.rs` (`Command::Inbox` fields, help text); `src/main.rs` (dispatch, legacy mapping, deprecation line).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && cargo run -q -- inbox --help | grep -q -- "--replace"` (expected: PASS)
**Commit**: `feat(umbod-inbox): give umbod inbox the answer grammar`

## Step 2: Handler on the model
**Goal**: One handler, shaped like `run_answer_to`, that maps CLI modes onto `inbox::append_new` / `inbox::edit`.
**Implementation Logic**:
Rewrite `src/commands/pi/inbox.rs`:
- `run_inbox` / `run_inbox_to<W: Write>` take the topic pattern, an `InboxMutation { New { text, re_cycle }, Add { key, text }, Replace { key, text, re_cycle }, Remove { key } }` (or an equivalent that reuses `inbox::Edit`; do not duplicate it), the root, mode, color and writer.
- Order of operations: `open_repo_on_working_branch`, then `resolve_topic_pattern_in_project` (exactly one topic; an ambiguous pattern lists the candidates), then `canonicalize_id("N-", …)`, then mutate, then `render_summary`.
- `verb_object` is `"<new|add|replace|remove> N-003 in <slug>"`; `details_json` is `{key, path, re_cycle}`; no transition.
- Delete `InboxWrite`, `resolve_write`, `edit_targeted`, and the module's unit tests (covered by G3/G6).
- Update the `pi/mod.rs` shim and the module header doc.
**Deliverables**: `src/commands/pi/inbox.rs` (`run_inbox`, `run_inbox_to`, `InboxMutation`); `src/commands/pi/mod.rs` (`inbox` shim).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && ! grep -n "resolve_write\|InboxWrite" src/commands/pi/inbox.rs src/main.rs` (expected: PASS)
**Commit**: `refactor(umbod-inbox): map inbox modes onto the inbox model`

## Step 3: Guards G3–G6 by refactoring tests/cmd_inbox.rs
**Goal**: Each behaviour has one guard that can fail, built from the existing tests; the file ends up shorter.
**Implementation Logic**:
Follow the approved Test plan. Refactor; do not add.
- **G3**: merge `cmd_inbox_append_writes_text_to_inbox`, `…writes_key_before_timestamp`, `…second_append_mints_max_plus_one`, `…new_mints_keyed_entry_when_id_omitted` and `…multiple_entries_preserve_order_within_thread` into one test: format, `max+1`, order, and a TEXT with a blank line stays one block. Mutation: mint `max` instead of `max+1`, or skip `normalize_text`.
- **G4**: keep `…re_cycle_detected_as_inbox_re_cycle_signal` and add a `--replace` row. Delete `…re_cycle_emits_line_anchored_marker`. Mutation: drop `re_cycle` in Replace.
- **G5**: parameterise `…overwrite_replaces_one_entry_body_keeps_key_and_timestamp` and `…targeted_append_concatenates_onto_one_entry_body` over `--add`/`--replace`/`--remove`. Assert the target changed, key and timestamp are kept, and neighbours are byte-identical. Mutation: apply the edit to every entry.
- **G6**: one table-driven test on the spawned binary (reuse `spawn_inbox`). Rows:
  - each refusal (mode without `-i`, `-i` without a mode, TEXT with `--remove`, missing TEXT, empty TEXT, `--re-cycle` with `--add`/`--remove`, `--append` with a mode, missing `-t`);
  - the legacy `<topic> --append` (exit 0, stderr note);
  - an unknown `-i` (exit 4, key named);
  - an ambiguous `-t`.

  It replaces `cmd_inbox_resolve_write_initial_modes`, `cmd_inbox_cli_one_letter_short_flags`, `cmd_inbox_missing_topic_exit_code_is_argument`, `cmd_inbox_unknown_id_errors_by_name`, `…unknown_id_append_errors_by_name` and `…unknown_id_exit_code_is_not_found`. Mutation: remove `conflicts_with_all` from `--re-cycle`.
- Keep `cmd_inbox_append_unknown_topic_errors` only if G6's rows don't already cover it. Update `tests/help_smoke.rs` only if it breaks.
**Deliverables**: `tests/cmd_inbox.rs` (G3–G6, superseded tests removed); `tests/help_smoke.rs` (only if needed).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test cmd_inbox 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-inbox): guard the inbox grammar, fold superseded tests`
