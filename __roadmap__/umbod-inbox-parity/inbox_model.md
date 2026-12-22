# Inbox model: one parser, one writer

**Goal**: Move every INBOX parse, render, digest, mint and mutation into one new `src/inbox.rs`, and rewire the three current owners (`topics.rs`, `pi/inbox.rs`, `llm/inbox_ack.rs`) to it with no CLI change. Verifier: yes (persisted format plus the ack contract; failures are silent data loss).
**Pre-conditions**:
- [ ] `test ! -f skills/umbod/scripts/umbod/src/inbox.rs` → PASS (greenfield).
- [ ] `grep -q "pub fn split_entries" skills/umbod/scripts/umbod/src/commands/llm/inbox_ack.rs && grep -q "fn parse_inbox" skills/umbod/scripts/umbod/src/topics.rs` → PASS (the two parsers to merge still exist).
- [ ] `grep -q "pub fn canonicalize_q_id" skills/umbod/scripts/umbod/src/matcher.rs && grep -q "pub fn mint_next_id" skills/umbod/scripts/umbod/src/questions.rs` → PASS (helpers to reuse exist).
**Success Gates**:
- ⬜ [run] `cd skills/umbod/scripts/umbod && cargo test 2>&1 | grep "^test result" | grep -v " 0 failed"` prints nothing, and every suite ran.
- ⬜ [static] One parser: `! grep -rnE "fn (split_entries|parse_inbox|parse_inbox_entries|render_inbox|render_inbox_from_entries|append_inbox|append_inbox_with_next_key|edit_inbox_entry|clear_inbox|read_inbox|canonicalize_entry_key)\b" skills/umbod/scripts/umbod/src` and `! grep -rn "EntryKeyNotFound" skills/umbod/scripts/umbod/src`.
- ⬜ [static] `! git diff claude/goofy-mendel-2711c0...HEAD | grep -q "^+.*fn confirm_"` (the leaf adds no confirm scaffolding; `tests/cmd_discover.rs` has unrelated `confirm_*` tests for `discover --confirm`).
- ⬜ [report] G1 and G2 each shown going red under their named mutation (pasted failing output in the leaf report), then green.
- ⬜ [report] The repro still holds against the old binary and is fixed by the new one: an unkeyed block typed after `N-002` survives `--overwrite --id N-2` (CLI unchanged in this leaf).
**References**: Approved plan `~/.claude/plans/reply-1-radiant-blum.md` §"L1 inbox_model" and §"Test plan" (G1, G2, Culled). Current code: `src/topics.rs` (`parse_inbox`, `finish_entry`, `next_entry_key`, `write_entry_at_end`, `append_inbox*`, `edit_inbox_entry`, `lock_inbox`), `src/commands/llm/inbox_ack.rs` (`split_entries`, `entry_digest`, `render_inbox`, `ack_under_lock`, `build_inbox_entry_views`), `src/commands/pi/inbox.rs` (`build_entry`, `run_inbox`), `src/questions.rs` (`format_id`, `mint_next_id`), `src/matcher.rs` (`canonicalize_q_id`), `src/fs_util.rs` (`write_atomic`), spec `skills/umbod/references/folder-spec.md` §7.

## Step 1: The inbox model module
**Goal**: One parse/render/digest/mint over the blank-line rule in folder-spec §7.
**Implementation Logic**:
Create `src/inbox.rs` and register `pub mod inbox;` in `src/lib.rs`.
- `parse(text) -> Inbox { prefix: String, entries: Vec<Entry> }`. Split on runs of blank lines (whitespace-only lines count as blank).
- Leading Markdown heading lines (`# …`) at the top of the file are `prefix`, even when glued to the first block. That glued shape exists in every INBOX today, because `init` writes `# Inbox\n` and the old append did not add a blank line after it.
- A block is keyed iff its first line is `N-<digits>` and its second line parses as RFC 3339. `key` is canonical (`format_id("N-", rank)`), `timestamp` is verbatim, `body` is the remaining lines. An unkeyed block (legacy, written before keys existed) has `key: None`, `timestamp: None`, and the whole block as `body`.
- `Entry.block` is the trimmed block text, and `Entry.digest` is `digest(&block)`.
- `digest(text)` moves here from `inbox_ack::entry_digest`. It must stay byte-identical: lowercase SHA-256 hex of the trimmed block. A body line shaped like `N-7` is plain body text, because only a block's first two lines can form a header.
- `render(&Inbox) -> String`: the prefix (if non-empty) followed by one blank line, then each entry's block followed by `\n\n`. This is the one renderer.
- `next_key(&Inbox)`: `questions::mint_next_id("N-", ranks of keyed entries)`.
- `normalize_text(text)`: trim, then drop blank lines inside the text, so an umbod-written entry is always exactly one block.
- Generalise `matcher::canonicalize_q_id` into `pub fn canonicalize_id(prefix, s)` and keep `canonicalize_q_id` as the `Q-` wrapper.
- `InboxError { KeyNotFound { key }, Io { path, source } }`, mapped in `ux/error.rs` (`KeyNotFound` → `UmbodError::NotFound` naming the key).
**Deliverables**: `src/inbox.rs` (`Inbox`, `Entry`, `parse`, `render`, `digest`, `next_key`, `normalize_text`, `InboxError`, `InboxResult`); `src/lib.rs` (`pub mod inbox;`); `src/matcher.rs` (`canonicalize_id`); `src/ux/error.rs` (`From<InboxError> for UmbodError`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --lib && grep -q "pub fn parse" src/inbox.rs && grep -q "pub fn canonicalize_id" src/matcher.rs` (expected: PASS)
**Commit**: `feat(umbod-inbox): add the inbox model module`

## Step 2: Mutations under the lock, and the old owners removed
**Goal**: Every INBOX writer goes through `inbox.rs`, under `topics::lock_inbox`.
**Implementation Logic**:
- `append_new(topic, text, re_cycle) -> InboxResult<String>`:
  - lock, read, `parse`, mint `next_key`;
  - build `KEY\n<now rfc3339>\n[re: cycle-NNN ]<normalize_text(text)>`;
  - write it at end of file in place (the current `write_entry_at_end` behaviour). Make sure the existing content ends with a blank line first, so the new block is never glued to the heading or the previous entry;
  - `sync_data`, return the key.
- `edit(topic, key, Edit) -> InboxResult<String>`, with `Edit::{ Add { text }, Replace { text, re_cycle: Option<u32> }, Remove }`:
  - lock, read, `parse`, find the canonical key (none → `KeyNotFound`);
  - Add appends `normalize_text(text)` as new body line(s);
  - Replace sets the body to `[re: cycle-NNN ]normalize_text(text)`; without `re_cycle` the old `re:` line goes with the rest of the body;
  - Remove drops the entry;
  - `render`, then `fs_util::write_atomic`. Key and timestamp never change.
- Move `lock_inbox` and `InboxLock` into `inbox.rs` if nothing outside inbox code uses them. Otherwise leave them in `topics.rs`.
- Delete from `topics.rs`: `parse_inbox`, `finish_entry`, `entry_key_token`, `entry_header_rank`, `is_timestamp_line`, `next_entry_key`, `append_inbox`, `append_inbox_with_next_key`, `edit_inbox_entry`, `parse_inbox_entries`, `rebuild_entry`, `render_inbox_from_entries`, `inbox_prefix`, `InboxEntry`, `InboxEditMode`, `canonicalize_entry_key`, `read_inbox`, `clear_inbox` (the last two have no non-test callers), and `TopicsError::EntryKeyNotFound` together with its arms in `ux/error.rs` and `validate.rs`.
- Rewire `pi/inbox.rs`, keeping today's CLI: `InboxWrite::AppendNew` → `append_new`, `AppendTo` → `Edit::Add`, `Overwrite` → `Edit::Replace { re_cycle: None }`. `build_entry` moves into `append_new`.
**Deliverables**: `src/inbox.rs` (`append_new`, `edit`, `Edit`); `src/topics.rs` (inbox functions removed); `src/validate.rs` and `src/ux/error.rs` (`EntryKeyNotFound` arms removed); `src/commands/pi/inbox.rs` (calls `inbox::append_new` / `inbox::edit`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && ! grep -rn "EntryKeyNotFound\|fn append_inbox\|fn edit_inbox_entry" src` (expected: PASS)
**Commit**: `refactor(umbod-inbox): route every INBOX writer through the inbox module`

## Step 3: inbox-ack and show on the same model
**Goal**: `show` ids and `inbox-ack`'s matching come from the same `parse`, so they cannot drift.
**Implementation Logic**:
- In `llm/inbox_ack.rs`, delete `split_entries`, `entry_digest` and `render_inbox`.
- `ack_under_lock`: `inbox::parse`, match the items against `entry.digest`, partition into kept and acked, archive the acked blocks, then `inbox::render` (prefix kept) through `write_atomic`.
- `build_inbox_entry_views` builds from `inbox::parse` (fields unchanged in this leaf; `key` is added by `ack_show_keys`). `entry_preview` and `short_entry_id` stay.
- Update the test imports (`umbod::commands::llm::inbox_ack::entry_digest` → `umbod::inbox::digest`). The ack command's behaviour is unchanged except for the two fixes: the heading is never an entry, and editing one entry no longer changes another's digest.
**Deliverables**: `src/commands/llm/inbox_ack.rs` (`ack_under_lock`, `build_inbox_entry_views` on `inbox::parse`/`render`/`digest`); `src/commands/pi/show.rs` (unchanged API, compiles against it).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && ! grep -n "fn split_entries\|fn render_inbox\|fn entry_digest" src/commands/llm/inbox_ack.rs` (expected: PASS)
**Commit**: `refactor(umbod-inbox): read show and inbox-ack through the inbox module`

## Step 4: Guards G1 and G2, culls
**Goal**: The cornerstone (one parse, edits never damage neighbours) and the lock (unique keys under concurrency) are guarded, by refactoring tests rather than adding them.
**Implementation Logic**:
Follow the approved Test plan.
- **G1:** one parameterised unit test in `src/inbox.rs` `#[cfg(test)]`, rewritten from `tests/cmd_inbox.rs::cmd_inbox_body_contains_n7_does_not_steal_boundary_or_inflate_mint` and `cmd_inbox_body_with_blank_line_survives_edit_of_other_entry` (delete both there).
  - Rows (input classes): heading glued to the first block; a legacy unkeyed block; a keyed block with a `re:` line; a body line shaped like `N-7`; several blank lines between blocks; no trailing newline.
  - For each row: parse, apply `Edit::Add`, then `Edit::Remove`, to a different keyed entry, and assert that every other entry's `digest` is unchanged and the prefix is preserved.
  - Mutation to show red: make an unkeyed block attach to the preceding keyed entry (the old absorption).
- **G2:** extend `tests/cmd_inbox.rs::cmd_inbox_append_two_appends_serialise_under_flock` so it also asserts the two keys are distinct. Delete `tests/topics_io.rs::topics_io_append_inbox_concurrent_writes_do_not_corrupt`. Mutation to show red: mint before taking the lock.
- **Culls:** the remaining `topics_io_append_inbox_*`, `topics_io_read_inbox_empty_initially` and `topics_io_clear_inbox_*` (their functions are gone), and `tests/questions_parser.rs::questions_parser_mint_next_id_shared_by_q_and_n_keys` (covered by the `next_q_id` tests and G3).
- Digest byte-compatibility with the old `entry_digest` may be checked with a `confirm_*` test while building. Delete it before committing.
- Do not add tests beyond G1 and G2. Any other existing test that breaks is refactored to the new semantics.
**Deliverables**: `src/inbox.rs` (G1 test); `tests/cmd_inbox.rs` (G2 extended; two tests moved out); `tests/topics_io.rs` and `tests/questions_parser.rs` (culls).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test inbox 2>&1 | grep "^test result" | grep -v " 0 failed" | wc -l | grep -q "^ *0$"` (expected: PASS)
**Commit**: `test(umbod-inbox): guard the single parse and unique keys, cull superseded tests`
