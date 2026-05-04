# module_state

**Goal**: Implement the topic state machine (FSM), STATUS.md frontmatter schema, content-hash predicates, and auto-flip rules in the `state` module.
**Pre-conditions**:
- [ ] Branch `task/module-state` from `milestone/working-async-skill`
- [ ] `cargo_scaffold` complete; module files exist
**Success Gates**:
- ✅ `TopicState` enum covers all six states (active, needs-pi-review, blocked, paused, stalled, closed) with transition validation
- ✅ STATUS.md frontmatter parses to/from a typed struct via serde_yaml
- ✅ `pi_files_hash(topic_root)` returns deterministic SHA-256 over INTENT/INBOX/QUESTIONS/STATUS contents (mtime-independent)
- ✅ `auto_flip()` covers the three rules from the design with resolution-shaped signal classification
- ✅ Unit tests cover each transition + each auto-flip scenario
**References**: [R01 §FSM / §Auto-flip rules / §STATUS.md frontmatter](../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Authoritative spec

---

## Step 1: State enum + transition validator

**Goal**: Define the FSM as Rust types with runtime-validated transitions.

**Implementation Logic**:
1. In `src/state.rs`: `pub enum TopicState { Active, NeedsPiReview, Blocked, Paused, Stalled, Closed }` with `Serialize`/`Deserialize` (kebab-case rename) and `Display`.
2. `pub enum Trigger` with FSM edge labels: `PiAck`, `QuestionAnswered`, `IntentRevised`, `InboxReCycle`, `CycleCompleted`, `WkasPause`, `WkasResume`, `WkasClose`, `WkasReopen`, `StallThresholdReached`, `LlmAsk`, `EscalationTriggered`, `ProposedResolution`.
3. `pub fn can_transition(from: TopicState, trigger: Trigger) -> Result<TopicState, TransitionError>` returns the new state via match table per design's FSM.
4. Tests in `tests/state_transitions.rs` cover every legal transition + sample illegal ones.

**Deliverables**: `src/state.rs` with `TopicState`, `Trigger`, `TransitionError`, `can_transition`. `tests/state_transitions.rs`.
**Consistency Checks**: `cargo test --release state_transitions` (expected: PASS)
**Commit**: `feat(working-async): implement topic state FSM with transition validation`

---

## Step 2: STATUS.md frontmatter schema and round-trip I/O

**Goal**: Typed STATUS.md frontmatter with atomic write.

**Implementation Logic**:
1. `pub struct StatusFrontmatter { topic, state, priority, review_cadence, stall_threshold, escalation_reason, proposed_resolution }` with serde derive.
2. `pub enum Priority { High, Normal, Low }`, `pub enum ReviewCadence { PerCycle, OnMilestones }`, both kebab-case.
3. `pub fn parse_status(path: &Path) -> Result<(StatusFrontmatter, String)>` splits on `---` fences, parses YAML frontmatter, returns body.
4. `pub fn write_status(path: &Path, fm: &StatusFrontmatter, body: &str) -> Result<()>` writes via temp-file + atomic rename. Validates schema before write.
5. Round-trip tests in `tests/status_io.rs`.

**Deliverables**: `src/state.rs` extended with `StatusFrontmatter`, `Priority`, `ReviewCadence`, `parse_status`, `write_status`. `tests/status_io.rs`.
**Consistency Checks**: `cargo test --release status_io` (expected: PASS)
**Commit**: `feat(working-async): add STATUS.md frontmatter schema with atomic round-trip I/O`

---

## Step 3: Content-hash predicate

**Goal**: Deterministic content-hash over PI-owned files for sync-safe auto-flip.

**Implementation Logic**:
1. `pub fn pi_files_hash(topic_root: &Path) -> Result<[u8; 32]>` reads INTENT.md, INBOX.md, QUESTIONS.md, STATUS.md (in fixed order), concatenates with file-name delimiters, returns SHA-256.
2. Missing files treated as empty (graceful).
3. Tests in `tests/hash_stability.rs`: identical content ⇒ identical hash; modify any file ⇒ hash changes; touch mtime without content change ⇒ hash unchanged (use `filetime` crate to manipulate mtime).

**Deliverables**: `src/state.rs::pi_files_hash`. `tests/hash_stability.rs`.
**Consistency Checks**: `cargo test --release hash_stability` (expected: PASS)
**Commit**: `feat(working-async): add content-hash predicate for sync-safe auto-flip`

---

## Step 4: Auto-flip predicates and stall-counter

**Goal**: Implement the three auto-flip rules with resolution-shaped signal classification.

**Implementation Logic**:
1. `pub fn auto_flip(topic_root: &Path, status: &mut StatusFrontmatter, snapshot_loader: &dyn SnapshotLoader) -> Result<Vec<AutoFlipEvent>>`:
   - For `NeedsPiReview`: if `classify_signal(topic_root, snapshot_loader)?.is_resolution_shaped()`, flip → `Active`.
   - For `Blocked`: if `questions::count_open(topic_root)? == 0`, flip → `Active`.
   - `Stalled` does NOT auto-flip; only explicit `wkas resume`.
2. `fn classify_signal(...) -> Result<SignalClass>` enum: `WkasAck` | `QuestionAnswered { q_id }` | `IntentRevised` | `InboxReCycle { cycle: u32 }` | `Ambient` | `None`. Detection: compare current PI files vs snapshot; regex-match INBOX entries against `^re: cycle-\d+`; check QUESTIONS for newly-non-empty `*answer:*` blocks; check INTENT content-hash diff; check for `wkas ack` marker file.
3. `fn is_resolution_shaped(class: SignalClass) -> bool`: true for everything except `Ambient` and `None`.
4. `pub fn increment_stall_counter(topic_root, status)` and `pub fn reset_stall_counter(topic_root)` write to a hidden `.wkas/<topic>/counter` file (or git note); when counter reaches `status.stall_threshold`, flip → `Stalled`.
5. `SnapshotLoader` trait abstracts git-ref reading (implemented in `module_git_ops`).
6. Tests cover each path with synthetic topic dirs.

**Deliverables**: `src/state.rs` extended with `auto_flip`, `classify_signal`, `SignalClass`, `AutoFlipEvent`, `SnapshotLoader` trait, stall-counter functions. `tests/auto_flip.rs`.
**Consistency Checks**: `cargo test --release auto_flip` (expected: PASS)
**Commit**: `feat(working-async): implement auto-flip with resolution-shaped signal classification`
