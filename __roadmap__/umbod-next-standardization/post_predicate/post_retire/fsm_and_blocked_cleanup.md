# FSM + blocked cleanup

**Goal**: Remove the four never-constructed `Trigger` variants and the dead `Blocked` FSM edges; delete the dead `Blocked`-acceptance branch in `ack`; purge stale doc-comments.
**Pre-conditions**:
- [ ] `retire_wake_autoflip` merged; suite green
**Success Gates**:
- ⬜ no `Trigger::{LlmAsk,QuestionAnswered,IntentRevised,InboxReCycle}` in `src/` [static]
- ⬜ `can_transition` has no `Blocked`-producing edge and no dead-trigger edge into/out of `Blocked` (the `(Blocked, UmbodPause)→Paused` and `(Blocked, UmbodClose)→Closed` edges are RETAINED so a legacy on-disk `blocked` topic stays pausable/closable) [static]
- ⬜ `TopicState::Blocked` variant and `SignalClass::{QuestionAnswered,IntentRevised,InboxReCycle}` are kept [static]
- ⬜ `cargo clippy` clean (no `dead_code`); `cargo test --release` green [run]
**References**: [R01 §1c FSM cleanup + doc hygiene](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — dead-trigger list and doc sweep

## Step 1: Remove dead triggers + Blocked FSM edges
**Goal**: Prune the FSM to only live triggers.
**Implementation Logic**:
Delete the four never-constructed `Trigger` variants (`state.rs:83-104`) and their `can_transition` arms (`state.rs:144-145,152,162,177`), including `(Active, LlmAsk) => Blocked` and `(Blocked, QuestionAnswered) => Active`. Keep `TopicState::Blocked` (legacy parse/display) and the distinct `SignalClass::{QuestionAnswered,IntentRevised,InboxReCycle}` (constructed in `classify_signal`). Remove `is_resolution_shaped` and any other predicate that is now dead after L1/L2 (clippy will flag).
**Deliverables**: `src/state.rs` (`Trigger` enum + `can_transition` pruned; dead predicates removed).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && ! grep -q 'Trigger::LlmAsk' src/state.rs && cargo test --release state_transitions && cargo clippy --release -- -D warnings` (expected: PASS)
**Commit**: `refactor(umbod-state): drop dead FSM triggers and Blocked edges`

## Step 2: Dead `ack` branch + doc-comment hygiene
**Goal**: Remove the now-impossible `Blocked` acceptance path and stale prose.
**Implementation Logic**:
Remove the dead `Blocked`-acceptance branch + its comments in `commands/pi/ack.rs:126-158` (Blocked is never persisted now). Sweep doc-comments referencing `auto_flip`/`AutoFlipEvent`/`umbod wake`/"next wake" in `commands/llm/{ask,inbox_ack,mod,begin_cycle}.rs`, `validate.rs:33`, `git_ops.rs:543`, `ux/json.rs:44`, plus the two residual mentions the L2 verifier flagged: `commands/llm/mod.rs:134` ("next `umbod wake` flips the topic to `blocked`") and `main.rs:41` ("dead_code until the wake / ask / status handlers wire them in"). DO NOT edit `commands/shared/questions.rs` — its doc-comment sweep is owned by the parallel `derive_blocked_display` leaf to avoid a same-file conflict.
**Deliverables**: `src/commands/pi/ack.rs`; doc-comment edits in the listed files.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && ! grep -rq 'auto_flip\|umbod wake' src --include='*.rs' && cargo build --release` (expected: PASS)
**Commit**: `docs(umbod): purge stale auto_flip/wake references`
