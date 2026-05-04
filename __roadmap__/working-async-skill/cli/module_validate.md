# module_validate

**Goal**: Schema and integrity validation across STATUS.md, INTENT.md, INBOX.md, QUESTIONS.md, and cycle dirs. Powers `wkas validate` and the pre-commit hook.
**Pre-conditions**:
- [ ] Branch `task/module-validate` from `milestone/working-async-skill`
- [ ] `cargo_scaffold` complete; depends conceptually on `module_state` schema and `module_topics`/`module_cycles` parsers (but can be developed in parallel using forward references; integration tests come later)
**Success Gates**:
- ✅ Every topic-level invariant from the design has a check function: STATUS schema valid, QUESTIONS format parseable, no orphan cycle dirs, branch alignment, cycle-dir immutability
- ✅ `validate_topic(topic) -> ValidationReport` aggregates check results with file paths and line numbers
- ✅ `validate_project(root) -> Vec<ValidationReport>` runs across all topics
- ✅ `--fix` (constrained: schema-only repairs) implemented with `--confirm` gate; `--fix` never rewrites semantic content
- ✅ Unit tests cover each check on synthetic broken topics
**References**: [R01 §wkas validate / §--fix is intentionally narrow](../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Per-check primitives

**Goal**: Each invariant from the design becomes a callable check returning `Result<(), Violation>`.

**Implementation Logic**:
1. `pub struct Violation { file: PathBuf, line: Option<u32>, code: ViolationCode, message: String }`. `ViolationCode` enum covers each invariant: `StatusFrontmatterSchema`, `QuestionsMalformed`, `OrphanCycleDir`, `BranchMisaligned`, `CycleDirHashDrift`, `MissingPiFile`, `IntentMissing`.
2. Implement check functions, each returning `Result<(), Vec<Violation>>`:
   - `check_status_schema(topic)`
   - `check_questions_format(topic)`
   - `check_orphan_cycles(topic, repo)`
   - `check_branch_alignment(topic, repo)` — current worktree branch matches `topic/<slug>`?
   - `check_cycle_immutability(topic, repo)` — delegates to `cycles::check_cycle_immutability` for each finalized cycle
   - `check_intent_present(topic)` — INTENT.md exists and non-empty
3. Tests in `tests/validate_checks.rs` per check, with synthetic broken topics built in `tempfile::tempdir()`.

**Deliverables**: `src/validate.rs` with `Violation`, `ViolationCode`, all per-check fns. `tests/validate_checks.rs`.
**Consistency Checks**: `cargo test --release validate_checks` (expected: PASS)
**Commit**: `feat(working-async): add per-invariant validation primitives`

---

## Step 2: Aggregator and reports

**Goal**: `validate_topic` and `validate_project` aggregate per-check results.

**Implementation Logic**:
1. `pub struct ValidationReport { topic: String, violations: Vec<Violation>, checks_run: u32 }`.
2. `pub fn validate_topic(topic: &Topic, repo: &Repository) -> ValidationReport` runs all checks, collects violations.
3. `pub fn validate_project(root: &Path) -> Result<Vec<ValidationReport>>` enumerates topics, runs `validate_topic` on each.
4. `pub fn report_human(reports: &[ValidationReport]) -> String` and `pub fn report_json(reports: &[ValidationReport]) -> String` for CLI rendering (terminal-aware colors handled in `cmd_ux_polish`).
5. Tests in `tests/validate_aggregator.rs`.

**Deliverables**: `src/validate.rs::validate_topic`, `validate_project`, `ValidationReport`, `report_human`, `report_json`. `tests/validate_aggregator.rs`.
**Consistency Checks**: `cargo test --release validate_aggregator` (expected: PASS)
**Commit**: `feat(working-async): aggregate validations into project-wide reports`

---

## Step 3: Constrained `--fix`

**Goal**: Schema-only auto-repair with confirmation gate.

**Implementation Logic**:
1. `pub fn fix_violations(reports: &[ValidationReport], confirm: bool) -> Result<FixSummary>` iterates violations and attempts repair only for these codes:
   - `StatusFrontmatterSchema` if a required field is missing → insert safe default (e.g., `priority: normal`, `state: active`, `stall_threshold: 3`).
   - `MissingPiFile` for INBOX/QUESTIONS → create empty file with valid header (`# Inbox\n` / `# Questions\n`).
   - YAML indentation/quoting issues → re-emit via `serde_yaml`.
2. **Never** auto-fix: invalid `state` enum value (don't guess), QUESTIONS semantic content, branch misalignment, cycle hash drift. These are reported, not repaired.
3. Without `--confirm`, prints the diff and exits without writing.
4. Tests in `tests/validate_fix.rs` — each fixable code, every unfixable code (assert no write).

**Deliverables**: `src/validate.rs::fix_violations`, `FixSummary`. `tests/validate_fix.rs`.
**Consistency Checks**: `cargo test --release validate_fix` (expected: PASS)
**Commit**: `feat(working-async): add constrained --fix for schema-level repairs only`
