# module_cycles

**Goal**: Cycle directory creation, immutable HANDOFF/ARTIFACTS/WORKLOG writers, immutability hash-check, content-hash-drift detection between begin-cycle and finish-cycle.
**Pre-conditions**:
- [ ] Branch `task/module-cycles` from `milestone/working-async-skill`
- [ ] `cargo_scaffold` complete
**Success Gates**:
- ✅ `begin_cycle()` creates `cycles/cycle-NNN/` with the next available number, snapshots PI files via `git_ops`
- ✅ `finish_cycle()` writes immutable HANDOFF/ARTIFACTS/WORKLOG with validated frontmatter; refuses on PI mid-cycle drift
- ✅ Cycle dir hash check detects manual edits to finalized cycles
- ✅ `last_cycle_mtime`, `next_cycle_number`, `latest_cycle` helpers implemented
- ✅ Unit tests cover happy path + concurrent-edit detection + orphan-cycle handling
**References**: [R01 §Cycle protocol / §finish-cycle / §Cycle dir immutability](../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Cycle dir lifecycle

**Goal**: Create cycle dirs, find latest cycle, detect orphans.

**Implementation Logic**:
1. `pub fn next_cycle_number(topic: &Topic) -> Result<u32>` scans `cycles/cycle-*/` and returns max+1 (or 0 if none).
2. `pub fn latest_cycle(topic: &Topic) -> Result<Option<u32>>` scans `cycles/cycle-*/` and returns max.
3. `pub fn last_cycle_mtime(topic: &Topic) -> Result<Option<SystemTime>>` returns mtime of `cycles/cycle-(max)/HANDOFF.md`.
4. `pub fn create_cycle_dir(topic: &Topic, n: u32) -> Result<PathBuf>` creates `cycles/cycle-NNN/` (zero-padded 3 digits). Errors if dir already exists.
5. `pub fn detect_orphan_cycle(topic: &Topic, repo: &Repository) -> Result<Option<u32>>` returns the latest cycle if its commit lacks the `cycle/<topic>/<N>` tag (= unfinished cycle from a prior crash).
6. Tests in `tests/cycle_lifecycle.rs`.

**Deliverables**: `src/cycles.rs` with these functions. `tests/cycle_lifecycle.rs`.
**Consistency Checks**: `cargo test --release cycle_lifecycle` (expected: PASS)
**Commit**: `feat(working-async): add cycle directory lifecycle helpers`

---

## Step 2: HANDOFF.md / ARTIFACTS.md / WORKLOG.md writers

**Goal**: Write the three per-cycle files immutably with validated frontmatter.

**Implementation Logic**:
1. `pub struct HandoffFrontmatter { cycle, topic, artifacts, roadmap_refs, next_decision, outcome }` with serde derive. `Outcome` enum: `Open`, `ProposedResolution`, `BlockedOnQuestions`, `Escalated`.
2. `pub fn write_cycle_files(topic: &Topic, n: u32, args: FinishCycleArgs) -> Result<()>` writes:
   - `cycles/cycle-NNN/HANDOFF.md` — frontmatter + brief body summarizing outcome
   - `cycles/cycle-NNN/ARTIFACTS.md` — pointer list of reports + roadmap nodes touched
   - `cycles/cycle-NNN/WORKLOG.md` — copied from `--worklog-file` arg
3. After write, set files to read-only (mode 0444 on Unix) for immutability hint.
4. `pub fn validate_handoff(path: &Path) -> Result<HandoffFrontmatter>` schema-validates a HANDOFF.md file.
5. Tests in `tests/handoff_io.rs`.

**Deliverables**: `src/cycles.rs` extended with `HandoffFrontmatter`, `Outcome`, `FinishCycleArgs`, `write_cycle_files`, `validate_handoff`. `tests/handoff_io.rs`.
**Consistency Checks**: `cargo test --release handoff_io` (expected: PASS)
**Commit**: `feat(working-async): add immutable cycle file writers with frontmatter validation`

---

## Step 3: Cycle dir immutability hash check

**Goal**: Detect when a finalized cycle directory has been hand-edited.

**Implementation Logic**:
1. `pub fn compute_cycle_dir_hash(cycle_dir: &Path) -> Result<[u8; 32]>` hashes the contents of HANDOFF/ARTIFACTS/WORKLOG (in fixed order).
2. At `finish_cycle` time, store the hash as a git note attached to the cycle's final commit (via `git2::Note`). Or store in a `.wkas-state` ref that maps cycle → hash.
3. `pub fn check_cycle_immutability(topic, repo, n) -> Result<()>` recomputes hash, compares to stored. Returns Err with details if drift detected.
4. Tests in `tests/cycle_immutability.rs` — write a cycle, modify a file in the cycle dir, check returns Err.

**Deliverables**: `src/cycles.rs::compute_cycle_dir_hash`, `check_cycle_immutability`. `tests/cycle_immutability.rs`.
**Consistency Checks**: `cargo test --release cycle_immutability` (expected: PASS)
**Commit**: `feat(working-async): add cycle directory immutability hash check`

---

## Step 4: Concurrent-edit drift detection

**Goal**: At `finish_cycle`, refuse if PI overwrote any PI file during the cycle.

**Implementation Logic**:
1. `begin_cycle` (caller in `commands` module) writes a snapshot ref via `git_ops::write_pi_snapshot` and stores the begin-time `pi_files_hash`.
2. `pub fn detect_concurrent_pi_edit(topic: &Topic, begin_hash: [u8; 32]) -> Result<DriftReport>`:
   - Compute current `pi_files_hash`.
   - If different, call `git_ops::diff_pi_snapshot(begin_cycle_ref, current)` to identify which files changed.
   - Return `DriftReport { drifted_files: Vec<PathBuf>, diff_summary: String }`.
3. `finish_cycle` (caller) refuses with `Err(WorkingAsyncError::ConcurrentPiEdit(report))` if drifted.
4. `wkas abort-cycle` is the recovery path (deletes the partial cycle dir, releases flock).
5. Tests in `tests/cycle_drift.rs` — happy path (no drift), drift on each PI file, abort-cycle cleanup.

**Deliverables**: `src/cycles.rs::detect_concurrent_pi_edit`, `DriftReport`. `tests/cycle_drift.rs`.
**Consistency Checks**: `cargo test --release cycle_drift` (expected: PASS)
**Commit**: `feat(working-async): add concurrent-PI-edit drift detection at finish-cycle`
