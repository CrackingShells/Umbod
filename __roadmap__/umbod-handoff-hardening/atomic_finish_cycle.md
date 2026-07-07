# Atomic finish-cycle: validate-before-write + reclaim (Bug #2)

**Goal**: Prevent illegal-transition orphans (validate before any FS write) and auto-reclaim pre-tag orphans so finish-cycle is re-run-safe.
**Pre-conditions**:
- [ ] Baseline `cargo test` green on the crate.
- [ ] Own task branch off current `claude/sleepy-visvesvaraya-64176d` HEAD.
**Success Gates**:
- ⬜ [run] Four new tests green: `finish_cycle_illegal_transition_writes_no_files`, `finish_cycle_reclaims_pre_tag_orphan` (incl. `0o444`-overwrite assertion), `finish_cycle_reclaims_uncommitted_status_crash`, `finish_cycle_does_not_reclaim_tagged_cycle`.
- ⬜ [static] `pre_tag_orphan_engaged` predicate includes `!re_run_safety_engaged`; reclaim never fires on a tagged/closed cycle (asserted).
- ⬜ [run] full `cargo test` green; `cargo clippy --all-targets -- -D warnings` clean.
**References**: plan §"Bug #2" (`~/.claude/plans/load-the-mac-os-quiet-lynx.md`); `finish_cycle.rs` re-run-safety ~239 / L3 gate ~253 / write_cycle_files ~273 / validation ~284 / commit_close_cycle ~836 / re_run_safety_engaged ~384; reuse `begin_cycle.rs:355-365` (relax_readonly+unlink), `cycles.rs` (CYCLE_FILES, cycle_dir_path)

## Step 1: Prevention test (RED)
**Goal**: Lock "illegal transition writes nothing".
**Implementation Logic**:
Add `finish_cycle_illegal_transition_writes_no_files` to `tests/cmd_finish_cycle.rs`. Scaffold a topic in a state whose finish-cycle transition is illegal (e.g. `blocked` + per-cycle cadence + `Open` outcome); run finish-cycle; assert it errors AND `cycles/cycle-NNN/{HANDOFF,ARTIFACTS,WORKLOG}.md` do not exist. Fails today (files written before validation).
**Deliverables**: `tests/cmd_finish_cycle.rs` — test fn `finish_cycle_illegal_transition_writes_no_files`.
**Consistency Checks**: `cargo test --test cmd_finish_cycle finish_cycle_illegal_transition_writes_no_files` (expected: FAIL)
**Commit**: `test(umbod-finish-cycle): assert illegal transition writes no cycle files`

## Step 2: Hoist validation above write_cycle_files (2a, GREEN)
**Goal**: Fail fast before any FS side effect.
**Implementation Logic**:
In `run_finish_cycle_as`, move `parse_status(&topic.status_path)` + `apply_cadence_and_outcome(&mut new_status, args)` to run under the flock but **before** `write_cycle_files`. These are pure reads + `can_transition` (no side effects). Thread the resulting `new_status` into the existing stall-counter block and `write_status` without recomputation.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — reordered validation in `run_finish_cycle_as`.
**Consistency Checks**: `cargo test --test cmd_finish_cycle finish_cycle_illegal_transition_writes_no_files` (expected: PASS)
**Commit**: `fix(umbod-finish-cycle): validate transition before writing cycle files`

## Step 3: Reclaim tests (RED)
**Goal**: Lock the three reclaim behaviors before implementing 2b.
**Implementation Logic**:
Add to `tests/cmd_finish_cycle.rs`: (a) `finish_cycle_reclaims_pre_tag_orphan` — pre-create the `0o444` triple, no tag, STATUS committed-`active`; assert finish-cycle succeeds AND the files were rewritten with fresh content (defeats `0o444`). (b) `finish_cycle_reclaims_uncommitted_status_crash` (mandatory) — pre-create `0o444` triple AND leave STATUS modified-uncommitted (`needs-pi-review`) with HEAD `active`, no tag; assert success and that the STATUS-restore path ran. (c) `finish_cycle_does_not_reclaim_tagged_cycle` — a tagged/closed cycle must take the `re_run_safety` resume-merge-back path, files untouched.
**Deliverables**: `tests/cmd_finish_cycle.rs` — three test fns above.
**Consistency Checks**: `cargo test --test cmd_finish_cycle reclaim` (expected: FAIL)
**Commit**: `test(umbod-finish-cycle): assert pre-tag orphan reclaim + tagged-cycle exclusion`

## Step 4: Auto-reclaim pre-tag orphans (2b, GREEN)
**Goal**: Self-heal pre-tag orphans on retry.
**Implementation Logic**:
Add `pre_tag_orphan_engaged(repo, topic, cycle_n) -> Result<bool>` = `!re_run_safety_engaged(..)` AND any `CYCLE_FILES` present in `cycles/cycle-NNN/`. Between re-run-safety (239) and the L3 gate (253), if engaged call new helper `reclaim_pre_tag_orphan`: (1) `relax_readonly` + unlink the triple (reuse `begin_cycle.rs:355-365` pattern), keeping the cycle dir; (2) if worktree `STATUS.md` differs from HEAD, restore it via a **path-scoped forced** libgit2 checkout (`CheckoutBuilder::new().path("__threads__/<slug>/STATUS.md").force()`) — net-new machinery, scoped and conditional. Assert the mutual-exclusion invariant (never runs when a tag exists). Fall through to the unchanged L3 gate so other untraced files still refuse.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — fns `pre_tag_orphan_engaged`, `reclaim_pre_tag_orphan`; wiring + invariant assertion.
**Consistency Checks**: `cargo test --test cmd_finish_cycle` (expected: PASS)
**Commit**: `fix(umbod-finish-cycle): auto-reclaim pre-tag orphans on retry`

## Step 5: Verify (full suite + lint)
**Goal**: No regressions.
**Implementation Logic**:
Full crate suite + clippy; fix fallout.
**Deliverables**: (no new files) — green suite.
**Consistency Checks**: `cargo test && cargo clippy --all-targets -- -D warnings` (expected: PASS)
**Commit**: `test(umbod-finish-cycle): confirm full suite green after atomicity fixes`
