# Validate Detections

**Goal**: `validate` detects a STATUS `topic` that differs from its folder and leftover conflict markers, and reports a missing `refs/umbod` hash ref as an advisory instead of hash drift — detection only, never a fix.
**Pre-conditions**:
- [ ] Level 1 merged (the removal shrank the `ViolationCode` match sites); task branch cut from the integration tip; baseline green
- [ ] Campaign Gotchas read in full — advisories are never violations
**Success Gates**:
- ⬜ `topic: other` in `__threads__/alpha/STATUS.md` → `validate` exit 1 with code `status-topic-mismatch`
- ⬜ A `<<<<<<< ` / `=======` / `>>>>>>> ` trio in STATUS body, INTENT, INBOX or QUESTIONS → `conflict-markers`; the same trio inside a fenced code block, or a lone setext `=======`, → no violation
- ⬜ A tagged cycle whose `refs/umbod/cycle-hashes/...` ref is absent → `validate` exit 0, no `cycle-dir-hash-drift`, and an advisory naming the missing ref (human and `--json` `advisories` array); an edited sealed file with its ref present still yields `cycle-dir-hash-drift`
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes with the new "(N checks)" counts
**References**: `src/validate.rs` — `ViolationCode` (declaration ~`:86`, `as_str`), `check_status_schema` `:208`, `check_cycle_immutability` ~`:410`, `ValidationReport` `:740`, `validate_topic` `:819`, `lenient_validate` ~`:907`; `src/cycles.rs` `load_cycle_hash` `:880`, `check_cycle_immutability` ~`:922-937`; `tests/validate_checks.rs`, `tests/validate_aggregator.rs:69,89,103`

## Step 1: Pin the detections
**Goal**: Red tests for each new detection and the advisory.
**Implementation Logic**:
In `tests/validate_checks.rs` add one test per Success Gate shape (using its local `scaffold_topic`); in `tests/validate_aggregator.rs` assert the new `checks_run` value and the `advisories` field in JSON. Include the negative cases (fenced code, setext underline, ref present + edit still drifts).
**Deliverables**: `tests/validate_checks.rs` — `status_topic_mismatch_detected`, `conflict_markers_detected_in_each_pi_file`, `conflict_markers_in_fenced_code_ignored`, `setext_underline_not_a_conflict_marker`, `missing_hash_ref_is_advisory_not_drift`, `edited_sealed_file_still_drifts`; `tests/validate_aggregator.rs` — updated `checks_run` assertions, `advisories` JSON assertion
**Consistency Checks**: `cargo test --test validate_checks --test validate_aggregator` (expected: FAIL)
**Commit**: `test(validate): pin topic mismatch, conflict markers and hash-ref advisory`

## Step 2: Add the two violation codes
**Goal**: Detect the two new fault shapes.
**Implementation Logic**:
Add `ViolationCode::StatusTopicMismatch` (`status-topic-mismatch`) — compare parsed `topic` with `topic.slug` (works in the strict and the lenient path) — and `ViolationCode::ConflictMarkers` (`conflict-markers`) — line-anchored scan of STATUS body (below the closing fence), INTENT.md, INBOX.md, QUESTIONS.md requiring an open `<<<<<<< `, a `=======` and a close `>>>>>>> ` in order, skipping fenced code blocks. Wire into `validate_topic`, update the `checks_run` count and its doc comment. The actual commit carries a `BREAKING CHANGE:` footer: hook-enabled projects with either shape will now fail `git commit`.
**Deliverables**: `src/validate.rs` — `ViolationCode::StatusTopicMismatch`, `ViolationCode::ConflictMarkers`, `check_status_topic_matches_folder`, `check_conflict_markers`, updated `validate_topic`
**Consistency Checks**: `cargo test --test validate_checks -- status_topic_mismatch_detected conflict_markers` (expected: PASS)
**Commit**: `feat(validate): detect topic/folder mismatch and leftover conflict markers`

## Step 3: Report a missing hash ref as an advisory
**Goal**: A clone without `refs/umbod/*` is not blocked by the hook.
**Implementation Logic**:
Add `advisories: Vec<String>` to `ValidationReport` (serialized; empty array in JSON when none). In the immutability check, a tagged cycle whose hash ref is absent produces an advisory (`"cycle/{slug}/{n:03} has no refs/umbod/cycle-hashes ref in this repository; immutability is not checked for it"`) instead of `CycleDirHashDrift`. Render advisories in `pi/validate.rs` (`ValidateView` human `note:` lines and JSON); they never change the exit code.
**Deliverables**: `src/validate.rs` — `ValidationReport::advisories`, missing-ref branch; `src/cycles.rs` — distinguishable "no stored hash" result if needed; `src/commands/pi/validate.rs` — advisory rendering
**Consistency Checks**: `cargo test --test validate_checks --test validate_aggregator` (expected: PASS); `cargo test --test precommit_e2e` (expected: PASS)
**Commit**: `fix(validate): report a missing hash ref as an advisory, not drift`

## Step 4: Docs and regenerated counts
**Goal**: The validate docs list exactly what is checked.
**Implementation Logic**:
docs/cli.md validate section: code list (add the two codes, explain advisories); `skills/umbod/references/folder-spec.md:119` (now truthfully: validate flags a `topic`/folder mismatch) and `:347` (hook protection is keyed on tagged cycles); `cargo build --release && cargo run --example regen_docs -- --write` to refresh the "(N checks)" example lines.
**Deliverables**: `docs/cli.md` validate section; `skills/umbod/references/folder-spec.md`
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(validate): list the new detections and advisories`
