# Shared selection predicate

**Goal**: Consolidate the triplicated selection/flip logic into one read-only predicate; exclude `needs-pi-review` until `ack`; derive blocked-ness from open hard questions.
**Pre-conditions**:
- [ ] Baseline `cargo test --release` green on the integration branch
**Success Gates**:
- ⬜ A single shared helper is the only place computing eligibility; `topics::select_next_topic` and `next.rs` delegate to it [static]
- ⬜ A `needs-pi-review` topic with a resolution-shaped edit is NOT selected (test) [run]
- ⬜ An `active`/`pi-reviewed` topic with an open hard question is excluded from selection (test) [run]
- ⬜ `cargo test --release` and `cargo clippy` green [run]
**References**: [R01 §1a Single read-only selection predicate](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — semantics and surviving predicates

## Step 1: Extract the shared read-only eligibility predicate
**Goal**: One source of truth for topic eligibility + ranking, consuming only content predicates (no reactivation).
**Implementation Logic**:
Create a small read-only module (e.g. `src/selection.rs`) exposing `topic_eligibility(topic, repo) -> Eligibility` and `select_ranked(topics, clock) -> Option<&Topic>`. Eligibility is: eligible iff `state ∈ {Active, PiReviewed}` AND `state::count_open_hard_questions(root) == 0`; otherwise excluded with a reason — `needs-pi-review` → "run `umbod ack`"; open hard Q → "blocked: N open hard question(s)" (derived, not a persisted state); `paused`/`stalled`/`closed` → their respective reasons. Ranking key unchanged: `(priority, first-cycle bump, last-cycle mtime)`. **Remove the `needs-pi-review → active` `is_resolution_shaped()` reactivation entirely.** Point `topics::select_next_topic` (`src/topics.rs:444-474`) at this predicate.
**Deliverables**: `src/selection.rs` (`Eligibility` enum, `topic_eligibility`, `select_ranked`); `src/topics.rs::select_next_topic` delegating to `selection`.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release selection topic_selection` (expected: PASS)
**Commit**: `refactor(umbod-selection): consolidate read-only eligibility predicate`

## Step 2: Route `umbod next` through the shared predicate
**Goal**: `next` reads its winner and trace from the shared predicate; drop stale auto-flip-preview rendering.
**Implementation Logic**:
Rewrite `commands/pi/next.rs::build_trace` + `pick_winner` to consume `selection` (drop the local `NeedsPiReview`/`Blocked`/stall arms, `state_after_preview`, `fired_flips`). Rework `NextView::to_document`: title `"next selection: …"` (was `"next-wake winner:"`, `next.rs:102-105`); drop the `"→ preview {state}"` and `"auto-flips: {flips}"` trace formatting (`next.rs:118-146`); `excluded_reason` now comes from `Eligibility`.
**Deliverables**: `commands/pi/next.rs` (`build_trace`, `pick_winner`, `NextView::to_document`) delegating to `selection`; no `is_resolution_shaped` call remains in `next.rs`.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release cmd_next && ! grep -q is_resolution_shaped src/commands/pi/next.rs` (expected: PASS)
**Commit**: `refactor(umbod-next): drive selection and trace from shared predicate`
