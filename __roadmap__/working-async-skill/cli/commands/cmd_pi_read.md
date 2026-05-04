# cmd_pi_read

**Goal**: Implement PI-facing read commands: `status`, `show`, `asks`, `next`, `validate`, `repair`, `log`, `search-reports`.
**Pre-conditions**:
- [ ] Branch `task/cmd-pi-read` from `milestone/working-async-skill`
- [ ] Core modules complete
**Success Gates**:
- ✅ `wkas status` is the morning-coffee command: per-topic table with state, priority, last-cycle outcome, open Qs, escalation flag, age, stall-counter warning
- ✅ `wkas show <topic>` renders full topic snapshot
- ✅ `wkas asks` aggregates open questions + each topic's `next_decision` across the project
- ✅ `wkas next --explain` prints ranking trace for the next-wake selection
- ✅ `wkas validate [--fix --confirm]` runs validation with optional repair
- ✅ All commands honor `--no-color` and `--json`
- ✅ Tests cover output shape under both human-readable and JSON modes
**References**: [R01 §status / §asks / §next / §validate](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: status + show

**Goal**: Topic dashboard rendering.

**Implementation Logic**:
1. `pub fn run_status(root, detailed: bool, json: bool)`:
   - `topics::enumerate_topics(root)`.
   - For each: read STATUS, latest cycle outcome (from `cycles::latest_cycle` + HANDOFF parse), open-question count, age = now - `last_pi_signal_at` (computed from filesystem), stall-counter value.
   - Render a table (human) or JSON array. Yellow row when stall counter == threshold-1; red when stalled.
   - `--detailed` adds STATUS frontmatter dump.
2. `pub fn run_show(topic, root, json: bool)`:
   - One-topic deep dump: STATUS frontmatter, INTENT, latest HANDOFF, latest WORKLOG, open Qs, recent commits on topic branch.
3. Tests in `tests/cmd_dashboard.rs`.

**Deliverables**: `src/commands/pi/{status,show}.rs::run_status`, `run_show`. `tests/cmd_dashboard.rs`.
**Consistency Checks**: `cargo test --release cmd_dashboard` (expected: PASS)
**Commit**: `feat(working-async): implement wkas status and show`

---

## Step 2: asks + next

**Goal**: Cross-topic question dashboard + selection preview.

**Implementation Logic**:
1. `pub fn run_asks(root, json)`:
   - Iterate topics, collect open questions via `questions::parse_questions` + `next_decision` from latest HANDOFF.
   - Render as table or JSON. Group by topic. Include "STALLED — run wkas resume" for stalled topics with a pointer to recent HANDOFF.
2. `pub fn run_next(root, explain: bool, json)`:
   - Apply auto-flips (transparent), filter `Active`, rank, return chosen topic.
   - With `--explain`: print ranking inputs (priority, last_cycle_at, auto-flips applied, why each candidate was/wasn't selected).
   - **Does not** mutate state; pure preview.
3. Tests in `tests/cmd_asks_next.rs`.

**Deliverables**: `src/commands/pi/{asks,next}.rs`. `tests/cmd_asks_next.rs`.
**Consistency Checks**: `cargo test --release cmd_asks_next` (expected: PASS)
**Commit**: `feat(working-async): implement asks and next commands`

---

## Step 3: validate + repair

**Goal**: Wire `validate::validate_project` and constrained `--fix` into the CLI.

**Implementation Logic**:
1. `pub fn run_validate(root, fix: bool, confirm: bool, json)`:
   - Calls `validate::validate_project`.
   - Renders report (human or JSON).
   - With `--fix` (no `--confirm`): prints diff, exits 0.
   - With `--fix --confirm`: applies fixes, prints summary.
   - Exit code: 0 = no violations, 1 = violations present.
2. `pub fn run_repair(topic, root)`:
   - Last-resort repair for a single topic: load STATUS, attempt schema fix, prompt for `--confirm`. Distinguishes from `--fix` by being scoped to one topic with a more aggressive (but still schema-only) policy.
3. Tests in `tests/cmd_validate.rs`.

**Deliverables**: `src/commands/pi/{validate,repair}.rs`. `tests/cmd_validate.rs`.
**Consistency Checks**: `cargo test --release cmd_validate` (expected: PASS)
**Commit**: `feat(working-async): wire validate and repair commands`

---

## Step 4: log + search-reports

**Goal**: Lightweight read commands for reviewing past work.

**Implementation Logic**:
1. `pub fn run_log(topic, cycle: Option<u32>, root, json)`:
   - With `--cycle N`: print HANDOFF + WORKLOG for cycle N.
   - Without: list all cycles with one-line summaries.
2. `pub fn run_search_reports(query, topic_filter, type_filter, root, json)`:
   - Walk `__reports__/<topic>/<round>-<name>_v<version>.md`, filter, grep for query, return paths + matching lines.
   - Honors `--type <name>` filter (prefix match on the `<name>` segment of the report filename).
3. Tests in `tests/cmd_log_search.rs`.

**Deliverables**: `src/commands/pi/{log,search_reports}.rs`. `tests/cmd_log_search.rs`.
**Consistency Checks**: `cargo test --release cmd_log_search` (expected: PASS)
**Commit**: `feat(working-async): add log and search-reports commands`
