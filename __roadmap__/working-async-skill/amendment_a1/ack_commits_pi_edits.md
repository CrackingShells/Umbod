# Wkas ack commits pending PI file edits

**Goal**: Extend `wkas ack` so it commits any pending edits to the four PI files (STATUS / INTENT / INBOX / QUESTIONS) on main, using a new `CommitType::PiAck` for `git log --grep`-friendly attribution. Marker file behavior is preserved.
**Pre-conditions**:
- [ ] Branch `task/a1-ack-commits-pi-edits` from `milestone/working-async-skill`
- [ ] Architecture report's `wkas ack` enhancement section reviewed
**Success Gates**:
- ⬜ `CommitType::PiAck` exists in `src/commits.rs`; serializes as `pi-ack`
- ⬜ `wkas ack <topic>` commits pending changes to the four PI files (and only those) when at least one differs from HEAD; commit scope is the topic slug; message format is `pi-ack(<topic>): <summary>`
- ⬜ `wkas ack <topic>` is idempotent: running it twice in a row with no PI-file edits between produces zero new commits (marker file is still refreshed each run)
- ⬜ `wkas ack <topic>` does NOT commit unrelated staged or unstaged changes (e.g., draft files, code edits)
- ⬜ `tests/cmd_ack.rs` extended with cases: commit-when-changed, no-op-when-unchanged, ignores-unrelated-staged, multiple-runs-idempotent
- ⬜ `tests/commit_format.rs` audit passes for `pi-ack` type
- ⬜ Full test suite passes
**References**: [R01 gap analysis](../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md) — root cause, [R02 architecture](../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md) — `wkas ack` enhancement section

---

## Step 1: Add `CommitType::PiAck` to commits module

**Goal**: One-line type addition + format audit update.

**Implementation Logic**:
1. In `src/commits.rs`: add `PiAck` variant to `CommitType` enum. `Display` impl returns `"pi-ack"` (kebab-case). Maintain `EXHAUSTIVE` annotation.
2. In `tests/commit_format.rs`: extend the audit test regex/whitelist to accept `pi-ack(<scope>): <description>` as a legal commit shape produced by `wkas`.

**Deliverables**: `src/commits.rs::CommitType::PiAck`, `tests/commit_format.rs` (audit accepts `pi-ack`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release commit_format 2>&1 | tail -3` (expected: PASS)
**Commit**: `feat(working-async): add CommitType::PiAck for PI-acknowledgement commits`

---

## Step 2: Wire `wkas ack` to commit pending PI-file edits

**Goal**: Implement the commit step in `run_ack`.

**Implementation Logic**:
1. In `src/commands/pi/ack.rs::run_ack`:
   - Existing marker write stays unchanged (write `<topic_root>/.wkas/ack` with timestamp).
   - Existing refusal logic stays (refuse on `paused` or `closed`).
   - New: open the project repo, compute the diff between `HEAD` and the working tree for the four PI files (`STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md` under `__threads__/<topic>/`).
   - If at least one differs: stage exactly those four paths via `index.add_path` (selectively — never `add_all`), build the tree, create a commit on the current branch with message `pi-ack(<topic>): acknowledge review` (or summary derived from which files changed). Use libgit2's `commit()` directly (consistent with `init` / `pause` / `close` / `priority`; bypasses pre-commit hook).
   - If none differ: skip the commit (no `--allow-empty`); marker write is sufficient.
   - On `--json`: emit `{ "ok": true, "command": "ack", "topic": "<slug>", "marker": "<path>", "commit": "<sha-or-null>", "files_committed": ["..."] }`.
   - On human mode: print `✓ ack <topic>: <N> file(s) committed (<short-sha>)` or `✓ ack <topic>: marker refreshed (no pending edits)`.
2. Path discovery uses existing `Topic::status_path` / `intent_path` / `inbox_path` / `questions_path` helpers.

**Deliverables**: `src/commands/pi/ack.rs::run_ack` (extended with the commit step), updated module doc comment.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release cmd_ack 2>&1 | tail -3` (expected: PASS)
**Commit**: `feat(working-async): wkas ack commits pending PI file edits with pi-ack type`

---

## Step 3: Extend cmd_ack test suite for the new commit behavior

**Goal**: Lock in the four behavioral guarantees from the success gates.

**Implementation Logic**:
1. In `tests/cmd_ack.rs`, add tests:
   - `cmd_ack_commits_pi_edits_when_changed`: edit `INTENT.md`, run `run_ack`, assert a new commit exists with message starting `pi-ack(<topic>):` and tree contains the four PI files.
   - `cmd_ack_no_commit_when_no_changes`: run `run_ack` twice without edits between; assert zero new commits beyond the baseline.
   - `cmd_ack_ignores_unrelated_staged_changes`: stage a non-PI file (e.g., `draft.md` outside `__threads__/`), run `run_ack` after editing one of the four PI files; assert the new commit's tree contains only the four PI files.
   - `cmd_ack_multiple_runs_idempotent`: 3 runs back-to-back with no edits; assert at most 1 commit total.
2. Existing refusal-on-paused/closed test cases remain.

**Deliverables**: `tests/cmd_ack.rs` (extended with 4 new tests).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release cmd_ack 2>&1 | grep -c 'test result: ok'` (expected: PASS)
**Commit**: `test(working-async): extend cmd_ack with PI-edit commit behavior assertions`
