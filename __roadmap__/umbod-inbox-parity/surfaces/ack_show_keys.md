# Keys in show and inbox-ack

**Goal**: `umbod show` exposes each entry's `N-` key next to its ack id, and `umbod inbox-ack --items` accepts any mix of SHA ids (guarded) and `N-` keys (unguarded). Verifier: yes (ack deletes data).
**Pre-conditions**:
- [x] `grep -q "pub fn parse" skills/umbod/scripts/umbod/src/inbox.rs && grep -q "inbox::parse" skills/umbod/scripts/umbod/src/commands/llm/inbox_ack.rs` → PASS (`inbox_model` merged; ack reads through the model).
**Success Gates**:
- ✅ [run] `cd skills/umbod/scripts/umbod && cargo test 2>&1 | grep "^test result" | grep -v " 0 failed"` prints nothing.
- ✅ [static] `grep -q "pub key: Option<String>" skills/umbod/scripts/umbod/src/commands/llm/inbox_ack.rs`.
- ✅ [static] `! git diff claude/goofy-mendel-2711c0...HEAD | grep -q "^+.*fn confirm_"` (the leaf adds no confirm scaffolding; `tests/cmd_discover.rs` has unrelated `confirm_*` tests for `discover --confirm`).
- ✅ [report] G7 and G8 each shown going red under their named mutation, then green; the report lists the tests they were refactored from.
**References**: Approved plan §"L2b", §"Test plan" (G7, G8). Code: `src/commands/llm/inbox_ack.rs` (`InboxEntryView`, `build_inbox_entry_views`, `ack_under_lock`, the unmatched-items refusal), `src/commands/pi/show.rs` (human inbox section around the `[ID …]` list, JSON `inbox` array), `src/cli.rs` `Command::InboxAck` (help text), `src/matcher.rs` `canonicalize_id`.

## Step 1: Keys in show
**Goal**: The PI and the agent can see which key to pass to `-i`, and which id to pass to ack.
**Implementation Logic**:
- `InboxEntryView` gains `pub key: Option<String>` (`None` for legacy unkeyed blocks), filled from `inbox::Entry.key`. JSON gets the field automatically.
- The human `show` list prints `N-003 [ID 1a2b3c4...] <preview>`, or `[ID …] <preview>` for an unkeyed entry. Keep the existing short-id rule (`short_entry_id`).
**Deliverables**: `src/commands/llm/inbox_ack.rs` (`InboxEntryView.key`, `build_inbox_entry_views`); `src/commands/pi/show.rs` (human inbox list line).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && grep -q "pub key: Option<String>" src/commands/llm/inbox_ack.rs` (expected: PASS)
**Commit**: `feat(umbod-show): show inbox entry keys next to ack ids`

## Step 2: inbox-ack accepts keys
**Goal**: A key is a convenience for humans; a SHA stays the agent's guard against content changing after it was read.
**Implementation Logic**:
- In `ack_under_lock`, resolve each item against the live `inbox::parse`:
  - a 64-char lowercase hex string matches `entry.digest`;
  - anything shaped `N-<digits>` is canonicalised with `canonicalize_id("N-", …)` and matches `entry.key`;
  - any other shape is unmatched.
- Collect the matches as a set of entry indices, so an entry named by both its SHA and its key is archived once.
- Any unmatched item refuses the whole ack, and INBOX is untouched (the current rule and message, extended to name unmatched keys).
- A legacy unkeyed block is ackable by SHA only.
- Update the `Command::InboxAck` doc and `long_about`: agents should pass the SHA from `show` (refused if the entry changed since it was read); a bare `N-` key is accepted without that check.
**Deliverables**: `src/commands/llm/inbox_ack.rs` (item resolution in `ack_under_lock`); `src/cli.rs` (`Command::InboxAck` help only).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build && cargo run -q -- inbox-ack --help | grep -qi "N-"` (expected: PASS)
**Commit**: `feat(umbod-inbox-ack): accept entry keys alongside SHA ids`

## Step 3: Guards G7 and G8 by refactoring the existing tests
**Goal**: Acking archives exactly what was named, and show's ids are the ones ack accepts.
**Implementation Logic**:
Follow the approved Test plan. Refactor; do not add.
- **G7**: parameterise `tests/cmd_inbox_ack.rs::cmd_inbox_ack_mismatch_refuses_and_leaves_inbox_untouched` and `…happy_path_archives_and_clears_acked_entries`. Take ids from `build_inbox_entry_views`, the same function `show` uses. Rows:
  - a stale SHA after an `inbox::edit(Add)` is refused, INBOX untouched;
  - an unknown key is refused, INBOX untouched;
  - a SHA and a key for two different entries archive both, and the rest are kept;
  - a legacy unkeyed block acked by SHA is archived.

  Mutation: resolve keys by position, or skip the digest comparison for SHA items.
- **G8**: refactor `tests/cmd_show.rs::show_json_includes_inbox_entries_with_ids` and `show_human_includes_short_inbox_ids` onto a keyed fixture (written through `inbox::append_new`) plus one legacy unkeyed block. Assert `key` is present or null, and that the human line carries the key. Mutation: always emit `key: None`.
- Leave the lock, atomic-replace, sealed-cycle and commit tests in `cmd_inbox_ack.rs` unchanged unless they break.
**Deliverables**: `tests/cmd_inbox_ack.rs` (G7); `tests/cmd_show.rs` (G8).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test cmd_inbox_ack --test cmd_show 2>&1 | grep "^test result" | grep -v " 0 failed" | wc -l | grep -q "^ *0$"` (expected: PASS)
**Commit**: `test(umbod-inbox-ack): guard key and SHA resolution and show/ack id agreement`
