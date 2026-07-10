# Flip umbod init start state to needs-pi-review

**Goal**: Make `umbod init` scaffold a topic's `STATUS.md` with `state: needs-pi-review` instead of `active`, so the topic is wake-excluded until the PI acts, and prove the gate with tests.
**Pre-conditions**:
- [ ] Own task branch off `main` HEAD (== current worktree HEAD; carries v0.5.2 + `NeedsPiReview` machinery).
- [ ] Baseline `cargo test` green at `skills/umbod/scripts/umbod`.
**Success Gates**:
- ⬜ [run] `cargo test --test cmd_init` green, including the flipped state assertion and the new gate test.
- ⬜ [behavioral] new test drives the real init path: after `run_init`, the topic is in `NeedsPiReview` and `select_next_topic` does NOT return it; after `run_ack` (→ `pi-reviewed`) it IS returned.
- ⬜ [run] full `cargo test` green — all `run_init`-based tests that assumed a fresh topic is `active` repaired.
- ⬜ [run] `cargo clippy --all-targets -- -D warnings` clean.
**References**: init literal `state: active` at `src/commands/pi/init.rs:319` (`write_topic_templates`); existing assertion `tests/cmd_init.rs:92`; selector `topics::select_next_topic` (eligible = `Active | PiReviewed`); ack FSM edge `(NeedsPiReview, PiAck) => PiReviewed` (`src/state.rs:161`); selector-test fixtures `tests/topic_selection.rs` (`write_status`, `StubClock`, `enumerate_topics`).

## Step 1: Tests first (RED)
**Goal**: Lock the new init contract + the wake-exclusion gate before touching production code.
**Implementation Logic**:
In `tests/cmd_init.rs`, flip the frontmatter assertion `status_body.contains("state: active")` → `"state: needs-pi-review"` (~line 92). Add a new integration test `init_topic_wake_excluded_until_ack`: run `run_init` in a git-initialised tempdir (reuse the existing fixture in this file that leaves HEAD on `main`); `enumerate_topics(root)` and assert the topic's `status.state == TopicState::NeedsPiReview`; assert `select_next_topic(topics, &clock)` is `None` (topic not surfaced) — use a trivial `CycleClock` stub (mirror `StubClock` from `tests/topic_selection.rs`) or the production clock; then run `run_ack` on the topic, re-`enumerate_topics`, and assert `select_next_topic` now returns it (state `PiReviewed`). Both changes fail against current code (init still writes `active`).
**Deliverables**: `tests/cmd_init.rs` — flipped state assertion; new test fn `init_topic_wake_excluded_until_ack` (imports `umbod::topics::{enumerate_topics, select_next_topic}`, `umbod::state::TopicState`, `umbod::commands` ack entry).
**Consistency Checks**: `cargo test --test cmd_init` (expected: FAIL)
**Commit**: `test(umbod-init-start-status): assert init starts needs-pi-review and is wake-excluded until ack`

## Step 2: Flip the init default + repair fallout (GREEN)
**Goal**: Change the single source of truth for init's start state and fix every dependent test.
**Implementation Logic**:
In `src/commands/pi/init.rs` `write_topic_templates`, change the frontmatter template line `state: active\n\` → `state: needs-pi-review\n\` (~line 319). This is the only production edit. Then repair fallout: several test files call `run_init` and then assume the topic is `active`/pickable (candidates: `cmd_state_transitions.rs`, `cmd_wake_diff.rs`, `cmd_priority.rs`, `cmd_pi_branch_alignment.rs`, `commit_format.rs`, `precommit_e2e.rs`, `roadmap_integration.rs`, `cmd_identity.rs`). For each test whose intent requires an `active` starting topic, restore that precondition minimally after `run_init` (e.g. drive `ack`→`begin-cycle`, or set STATUS state directly as the test already does for other fixtures) — do NOT weaken assertions and do NOT touch hand-built `state: active` fixtures that never went through `run_init` (`cmd_show.rs`, `validate_*`, `cycle_immutability.rs`, `render_golden.rs`, `topic_selection.rs`, `cmd_finish_cycle.rs`, `cmd_begin_cycle.rs`). Flag in the report any test where the fix is non-obvious.
**Deliverables**: `src/commands/pi/init.rs` — `state: needs-pi-review` literal in `write_topic_templates`; minimal repairs in the affected `run_init`-based test files.
**Consistency Checks**: `cargo test --test cmd_init` (expected: PASS)
**Commit**: `refactor(umbod-init-start-status): scaffold new topics in needs-pi-review`

## Step 3: Verify (full suite + lint)
**Goal**: No regressions anywhere in the crate.
**Implementation Logic**:
Run the full crate suite and clippy from `skills/umbod/scripts/umbod`. Resolve any remaining fallout surfaced by Step 2. Confirm the reminder's behavior end-to-end via the new gate test.
**Deliverables**: (no new files) — green suite.
**Consistency Checks**: `cargo test && cargo clippy --all-targets -- -D warnings` (expected: PASS)
**Commit**: `test(umbod-init-start-status): confirm full suite green after init start-state flip`
