# cmd_pi_lifecycle

**Goal**: Implement PI-facing lifecycle commands: `init`, `pause`, `resume`, `reopen`, `close`, `priority`.
**Pre-conditions**:
- [ ] Branch `task/cmd-pi-lifecycle` from `milestone/working-async-skill`
- [ ] All five core modules complete
**Success Gates**:
- ✅ `wkas init <slug>` scaffolds a topic dir, creates `topic/<slug>` branch + worktree, installs pre-commit hook on first project use, commits initial state
- ✅ `wkas pause/resume/reopen/close` flip STATUS state via valid FSM transitions; `reopen` requires `--confirm`
- ✅ `wkas priority <slug> <high|normal|low>` updates priority field
- ✅ Each refuses on illegal transition with clear error
- ✅ Integration tests in a temp git repo cover happy-path + every refusal path
**References**: [R01 §wkas init / §pause·resume·reopen·close](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: `wkas init`

**Goal**: Atomic topic scaffolding.

**Implementation Logic**:
1. `pub fn run_init(slug: &str, project_root: &Path) -> Result<()>` validates slug (`^[a-z][a-z0-9_-]*$`); refuses on collision with existing topic, dirty `main` working tree, or existing `topic/<slug>` branch.
2. Creates `__threads__/<slug>/` with four template files:
   - `STATUS.md` — frontmatter `state: active, priority: normal, review_cadence: per-cycle, stall_threshold: 3, escalation_reason: null, proposed_resolution: false`; body = one-line summary of intent (placeholder).
   - `INTENT.md` — frontmatter `topic: <slug>, created: <today>`; body = `# Brief\n\n<PI fills this in>`.
   - `INBOX.md` — `# Inbox\n`.
   - `QUESTIONS.md` — `# Questions\n`.
3. Calls `git_ops::create_topic_branch` + `create_worktree`.
4. Calls `git_ops::install_precommit_hook` (idempotent — succeeds on re-init across multiple topics).
5. Initial commit (via `git2`) on `topic/<slug>`: `feat(<slug>): scaffold topic`.
6. Tests in `tests/cmd_init.rs` use temp dirs.

**Deliverables**: `src/commands/pi/init.rs::run_init`. `tests/cmd_init.rs`.
**Consistency Checks**: `cargo test --release cmd_init` (expected: PASS)
**Commit**: `feat(working-async): implement wkas init with worktree + hook installation`

---

## Step 2: pause / resume / reopen / close

**Goal**: State transitions via FSM.

**Implementation Logic**:
1. `pub fn run_pause(topic: &str, root: &Path)`: load STATUS, `can_transition(_, WkasPause)`, write STATUS with `state: paused`.
2. `pub fn run_resume(topic, root)`: covers `paused → active` AND `stalled → active`. Use `can_transition(current, WkasResume)`.
3. `pub fn run_reopen(topic, root, confirm: bool)`: requires `confirm=true` flag; covers `closed → active` only. Without `--confirm`, prints "wkas reopen requires --confirm" and exits 1.
4. `pub fn run_close(topic, root)`: covers `* → closed` from any non-closed state. Prompts for `--confirm` if topic was active in the last cycle (mtime of latest HANDOFF within last 24h).
5. After successful state change: commit on the topic branch with `chore(<slug>): state change <from> → <to>`. (Don't run pre-commit hook for these meta-commits, or do — the hook should pass since STATUS schema is intact.)
6. Tests in `tests/cmd_state_transitions.rs`.

**Deliverables**: `src/commands/pi/{pause,resume,reopen,close}.rs`. `tests/cmd_state_transitions.rs`.
**Consistency Checks**: `cargo test --release cmd_state_transitions` (expected: PASS)
**Commit**: `feat(working-async): implement pause, resume, reopen, close commands`

---

## Step 3: priority

**Goal**: Update STATUS priority field.

**Implementation Logic**:
1. `pub fn run_priority(topic, root, level: Priority)`: load STATUS, set `priority`, write STATUS.
2. Refuses on closed topic.
3. Tests in `tests/cmd_priority.rs`.

**Deliverables**: `src/commands/pi/priority.rs::run_priority`. `tests/cmd_priority.rs`.
**Consistency Checks**: `cargo test --release cmd_priority` (expected: PASS)
**Commit**: `feat(working-async): implement priority command`
