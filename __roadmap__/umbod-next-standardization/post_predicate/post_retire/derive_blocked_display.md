# Derive-blocked display

**Goal**: Make `umbod show` and `umbod questions` derive blocked-ness from open hard questions at render time, so the "blocked" cue is not silently lost now that `Blocked` is never persisted.
**Pre-conditions**:
- [ ] `retire_wake_autoflip` merged (Blocked no longer written). Runs in parallel with `fsm_and_blocked_cleanup`.
**Success Gates**:
- ⬜ `umbod show` on a topic with an open hard question renders a blocked accent/row (test) [run]
- ⬜ `umbod questions` digest shows that topic as blocked (test) [run]
- ⬜ `cargo test --release` green [run]
**References**: [R01 §1d Derive-blocked display](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — the two silent-loss sites; shared color tables unchanged

## Step 1: Derive blocked-ness in `umbod show`
**Goal**: Show's accent + a status row reflect derived blocked-ness, not persisted state.
**Implementation Logic**:
In `commands/pi/show.rs:128-138`, compute a derived-blocked overlay from `state::count_open_hard_questions` (or the `selection` predicate) to drive the gutter accent and add a Status `KeyValues` row, instead of reading the persisted `TopicState` for that cue. Reword the id hint at `show.rs:272-274` from `umbod wake --json` to `umbod show --json`. Reuse the existing `TopicState → label/colour` tables in `ux/color.rs` / `ux/render/*` unchanged.
**Deliverables**: `src/commands/pi/show.rs` (derived-blocked accent + status row; reworded id hint).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release cmd_show` (expected: PASS)
**Commit**: `fix(umbod-show): derive blocked-ness from open hard questions`

## Step 2: Derive blocked-ness in `umbod questions`
**Goal**: The digest/table state fields reflect derived blocked-ness.
**Implementation Logic**:
In `commands/shared/questions.rs`, derive blocked-ness for the digest header/state field (`digest_to_document`, `build_digest_row`, `:181-247,421-457,483`) and `TableRowView.topic_state` (`:112-129,512`) from open hard questions rather than the raw persisted state. Leave `stall_message` (`:438-447`) unchanged (`Stalled` remains a finish-cycle-owned persisted state). While editing this file, also purge any `auto_flip`/`AutoFlipEvent`/`umbod wake`/"next wake" doc-comments in it (this leaf owns all `questions.rs` edits; the `fsm_and_blocked_cleanup` leaf deliberately skips it).
**Deliverables**: `src/commands/shared/questions.rs` (`digest_to_document`, `build_digest_row`, `TableRowView`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release questions` (expected: PASS)
**Commit**: `fix(umbod-questions): derive blocked-ness in digest and table`
