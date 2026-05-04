# cmd_llm_cycle

**Goal**: Implement LLM-facing cycle commands: `wake`, `diff`, `begin-cycle`, `finish-cycle`, `abort-cycle`.
**Pre-conditions**:
- [ ] Branch `task/cmd-llm-cycle` from `milestone/working-async-skill`
- [ ] Core modules complete
**Success Gates**:
- ✅ `wkas wake` selects the right topic, applies auto-flips, switches working tree to the topic's worktree, prints chosen topic + manifest paths
- ✅ `wkas diff` outputs a clean textual diff of PI files between snapshot refs
- ✅ `wkas begin-cycle` creates `cycles/cycle-NNN/`, snapshots PI files via git_ops, refuses on orphan prior cycle without `--resume`/`--abort-prior`
- ✅ `wkas finish-cycle` is atomic: drift check → write immutable cycle files → STATUS update → roadmap dirtree-rdm update (if applicable) → final commit + tag
- ✅ `wkas abort-cycle` cleanly removes a partial cycle dir
- ✅ Integration tests in temp git repo cover the full begin/finish loop and every refusal path
**References**: [R01 §wkas wake / §begin-cycle / §finish-cycle / §abort-cycle](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: `wake` + `diff`

**Goal**: Topic selection pipeline + PI-edit diffs.

**Implementation Logic**:
1. `pub fn run_wake(root, dry_run: bool, json)`:
   - Enumerate topics, apply auto-flips (mutate STATUS atomically per topic, log auto-flip events).
   - Filter `Active`, rank, pick top.
   - If `dry_run`: print result without switching working tree.
   - Otherwise: switch to topic's worktree (set `cwd` for downstream operations — but since `wake` returns to the caller, just print the worktree path; the LLM `cd`s to it). Actually: print structured output (chosen topic, branch, worktree path, manifest paths to read, auto-flips applied).
   - Exit non-zero with structured `{ "result": "no_eligible_topic" }` if none.
2. `pub fn run_diff(topic, from: Option<u32>, to: Option<u32>, root, json)`:
   - Resolve snapshot refs via `git_ops::diff_pi_snapshot`.
   - Default: from = `latest_cycle - 1`, to = `current` (live PI files vs prior cycle's snapshot).
   - Print diff (color-aware) or JSON.
3. Tests in `tests/cmd_wake_diff.rs`.

**Deliverables**: `src/commands/llm/{wake,diff}.rs`. `tests/cmd_wake_diff.rs`.
**Consistency Checks**: `cargo test --release cmd_wake_diff` (expected: PASS)
**Commit**: `feat(working-async): implement wake and diff commands`

---

## Step 2: `begin-cycle`

**Goal**: Open a new cycle atomically.

**Implementation Logic**:
1. `pub fn run_begin_cycle(topic, root, resume: bool, abort_prior: bool, json)`:
   - Detect orphan via `cycles::detect_orphan_cycle`. If present:
     - Without `--resume`/`--abort-prior`: refuse with structured error pointing at the orphan cycle path.
     - With `--abort-prior`: call `run_abort_cycle(topic)` first.
     - With `--resume`: take ownership of the orphan dir; do not create a new one.
   - `n = cycles::next_cycle_number(topic)?`.
   - `cycles::create_cycle_dir(topic, n)`.
   - Snapshot PI files: `git_ops::write_pi_snapshot(repo, topic, n, ...)`.
   - Output: `{ "cycle": n, "branch": "topic/<slug>", "manifest_paths": [...] }`.
2. Tests in `tests/cmd_begin_cycle.rs`.

**Deliverables**: `src/commands/llm/begin_cycle.rs::run_begin_cycle`. `tests/cmd_begin_cycle.rs`.
**Consistency Checks**: `cargo test --release cmd_begin_cycle` (expected: PASS)
**Commit**: `feat(working-async): implement begin-cycle with orphan handling`

---

## Step 3: `finish-cycle`

**Goal**: Atomic cycle finalization.

**Implementation Logic**:
1. `pub struct FinishCycleArgs { topic, outcome, next_decision, artifacts, roadmap_refs, worklog_file, escalation_reason: Option<String>, no_tag: bool }`.
2. `pub fn run_finish_cycle(args)`:
   - Per-topic flock acquired.
   - Drift check via `cycles::detect_concurrent_pi_edit`. On drift: refuse with the report.
   - `cycles::write_cycle_files(topic, n, args)` — writes immutable HANDOFF/ARTIFACTS/WORKLOG with validated frontmatter (`outcome` enum, `next_decision` non-empty unless `outcome == ProposedResolution`).
   - Update STATUS: `last_cycle_at` (computed; not stored), advance `state` per cadence policy:
     - `per-cycle` cadence → `state: NeedsPiReview`.
     - `on-milestones` cadence → `state: NeedsPiReview` only when outcome ∈ {`Escalated`, `ProposedResolution`, `BlockedOnQuestions`}.
   - Update stall counter: increment if outcome == `Open` and no resolution-shaped signal in the cycle; reset to 0 otherwise.
   - If counter ≥ `stall_threshold`: flip `state: Stalled`.
   - If topic has a roadmap: invoke `dirtree-rdm` via subprocess to update the roadmap node's status (`done` if outcome = `ProposedResolution` or `BlockedOnQuestions` per the leaf's success gates? — actually update to whatever the leaf says; for V1, just emit a one-line status note via dirtree-rdm `update`).
   - Final commit: `chore(<slug>): close cycle-NNN`. Tag `cycle/<slug>/NNN` unless `--no-tag`.
   - Release flock.
3. Tests in `tests/cmd_finish_cycle.rs` cover: each outcome, drift refusal, stall counter transitions, roadmap update path (skipped if no roadmap), `--no-tag`.

**Deliverables**: `src/commands/llm/finish_cycle.rs::run_finish_cycle`, `FinishCycleArgs`. `tests/cmd_finish_cycle.rs`.
**Consistency Checks**: `cargo test --release cmd_finish_cycle` (expected: PASS)
**Commit**: `feat(working-async): implement atomic finish-cycle with drift detection`

---

## Step 4: `abort-cycle`

**Goal**: Recovery from a partial cycle.

**Implementation Logic**:
1. `pub fn run_abort_cycle(topic, root)`:
   - Detect latest cycle dir.
   - If it has the cycle tag: refuse (cycle is finalized; cannot abort).
   - Otherwise: delete the cycle dir, release flock, print confirmation.
2. Tests in `tests/cmd_abort_cycle.rs` cover: abort-after-crash recovery, refusal on tagged cycle.

**Deliverables**: `src/commands/llm/abort_cycle.rs::run_abort_cycle`. `tests/cmd_abort_cycle.rs`.
**Consistency Checks**: `cargo test --release cmd_abort_cycle` (expected: PASS)
**Commit**: `feat(working-async): implement abort-cycle for crash recovery`
