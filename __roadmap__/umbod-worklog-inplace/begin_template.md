# begin-cycle WORKLOG template asset + write/commit

**Goal**: Introduce the canonical WORKLOG template asset + shared render/unauthored helpers, and have `begin-cycle` write and commit a writable template into every fresh cycle dir.
**Pre-conditions**:
- [ ] On a task branch cut from the integration tip `claude/finish-cycle-worklog-loss-6fcf1b`
- [ ] Build/test at `skills/umbod/scripts/umbod/`
**Success Gates**:
- ⬜ `render_worklog_template(slug, cycle_n)` and the unauthored predicate exist in `cycles.rs`, backed by `include_str!("assets/worklog_template.md")`, with passing unit tests
- ⬜ After `run_begin_cycle` on a fresh cycle, `cycles/cycle-NNN/WORKLOG.md` exists, is writable (unix `0o644`), and is committed (git-tracked, clean status)
- ⬜ `--resume` on an orphan does NOT overwrite an existing edited WORKLOG
- ⬜ `cargo build && cargo clippy --all-targets && cargo test` clean
**References**: [R01 §2a, §3](../../__reports__/umbod-worklog-inplace/00-test_definition_v0.md) — begin-template test matrix + fixtures

## Step 1: Template asset + shared render/unauthored helpers
**Goal**: Create the editable template asset and the single source of truth for rendering it and detecting an unauthored worklog.
**Implementation Logic**:
Add `src/assets/worklog_template.md` — a markdown skeleton whose headings implicitly define the sections an agent authors (Decision record, Work executed, Verifier verdict, Continuity notes), with `{{slug}}`/`{{cycle}}` placeholders.
In `cycles.rs`, add `render_worklog_template(slug: &str, cycle_n: u32) -> String` (backed by `include_str!("assets/worklog_template.md")`, substituting slug + zero-padded cycle) and `worklog_is_unauthored(bytes: &[u8], slug: &str, cycle_n: u32) -> bool` (true iff bytes are empty/whitespace-only OR byte-equal to the freshly-rendered template).
Both are the shared basis for begin-cycle (Step 2) and the finish-cycle gate (leaf `safety_gates`). Unit-test: rendered output contains slug + `cycle-NNN`; unauthored predicate returns true for template/empty, false for a one-byte edit.
**Deliverables**: `src/assets/worklog_template.md` (template with `{{slug}}`/`{{cycle}}` + authorable section headings); `src/cycles.rs::render_worklog_template`, `src/cycles.rs::worklog_is_unauthored`; `#[cfg(test)]` unit tests `render_worklog_template_substitutes_slug_and_cycle`, `worklog_is_unauthored_true_for_template_and_empty`, `worklog_is_unauthored_false_after_edit`.
**Consistency Checks**: `cargo test --lib worklog` (expected: PASS)
**Commit**: `feat(umbod-cycles): add WORKLOG template asset and render/unauthored helpers`

## Step 2: begin-cycle writes and commits the template
**Goal**: Materialize a writable, tracked WORKLOG template on fresh cycle creation only.
**Implementation Logic**:
In `begin_cycle.rs`, immediately after `create_cycle_dir` succeeds in the `!resumed` branch (~:271), write `render_worklog_template(&resolved.slug, cycle_n)` to `cycle_dir.join("WORKLOG.md")` at mode `0o644` (writable — do NOT seal).
Ensure it is committed: stage `__threads__/<slug>/cycles/cycle-NNN/WORKLOG.md` alongside `STATUS.md` in the begin commit (extend the `consume pi-reviewed` commit path, or add a dedicated commit if that conditional path is skipped, so the template is committed on EVERY fresh begin regardless of prior STATUS state).
The `!resumed` guard must gate only fresh-dir creation: verify against the `(orphan, resume, abort_prior)` arms so `--abort-prior`+fresh re-templates and `--resume` never re-templates. Resumed cycles must be left entirely untouched.
**Deliverables**: template-write + commit-staging code in `src/commands/llm/begin_cycle.rs` (fresh-cycle branch); the committed `WORKLOG.md` appears in `begin-cycle`'s commit tree.
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(umbod-begin-cycle): write and commit a writable WORKLOG template on fresh cycles`

## Step 3: begin-template tests
**Goal**: Pin the begin-cycle template behavior per R01 §2a.
**Implementation Logic**:
Add integration tests: (a) fresh begin-cycle yields a writable (`0o644`) WORKLOG that git-status reports as tracked/clean; (b) parameterized over `[(topic, cycle_n)]` — rendered template contains the right slug + `cycle-NNN` and not another topic's slug; (c) `--resume` on an orphan whose WORKLOG was hand-edited leaves those bytes byte-identical AND writable (`0o644`, closing R10).
Reuse the `tests/cmd_finish_cycle.rs` harness; add an `edit_worklog_in_place(cycle_dir, body)` helper.
**Deliverables**: tests in the begin-cycle test file — `begin_cycle_writes_writable_tracked_worklog_template`, `begin_cycle_template_carries_slug_and_cycle` (parameterized), `begin_cycle_resume_preserves_edited_worklog_and_mode`; shared helper `edit_worklog_in_place`.
**Consistency Checks**: `cargo test begin_cycle_writes_writable_tracked_worklog_template begin_cycle_template_carries_slug_and_cycle begin_cycle_resume_preserves_edited_worklog_and_mode` (expected: PASS)
**Commit**: `test(umbod-begin-cycle): cover WORKLOG template write, parametrization, and resume-safety`
