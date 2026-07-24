# Test-Definition Report — WORKLOG In-Place Ownership Refactor

**Topic:** umbod-worklog-inplace · **Round:** 00 · **Type:** test-definition

## 0. Scope pin

Grounded directly against the pre-refactor code at:
- `src/cycles.rs` — `write_cycle_files` (:442-498, reads `args.worklog_file` and copies bytes verbatim into `WORKLOG.md`), `CYCLE_FILES` (:643), `compute_cycle_dir_hash` (:668), `create_cycle_dir` (:278).
- `src/commands/llm/finish_cycle.rs` — `run_finish_cycle_as` (:187-424), `assert_clean_working_tree` (:775, called :298), `pre_tag_orphan_engaged` (:467) / `reclaim_pre_tag_orphan` (:506), `commit_close_cycle` (:1024).
- `src/commands/llm/begin_cycle.rs` — `create_cycle_dir` call (:271), `commit_status_flip` (:431).
- `src/ux/error.rs` — `UmbodError` taxonomy (`Refused` → `E_REFUSED`/exit 7, distinct from `Internal` → `E_INTERNAL`/exit 15).
- Existing fixture patterns: `tests/cmd_finish_cycle.rs` (1318 lines), `tests/handoff_io.rs`, `tests/cycle_immutability.rs`, `tests/precommit_e2e.rs` (`seal_cycle` helper, :487-538, already writes `WORKLOG.md` as a tracked in-cycle file directly — no `--worklog` flag involved).
- Confirmed: `src/assets/` and `include_str!`/`render_worklog_template` do not exist yet — this is greenfield code the refactor introduces. Confirmed 10 files reference `worklog_file`/`--worklog`/`worklog:` today: `tests/cmd_abort_cycle.rs`, `cmd_dashboard.rs`, `cmd_finish_cycle.rs`, `cmd_identity.rs`, `cmd_next_begin_flow.rs`, `commit_format.rs`, `cycle_immutability.rs`, `handoff_io.rs`, `roadmap_integration.rs`, `validate_checks.rs`.

Everything below is scoped to what this refactor changes. Tests that merely restate existing, unchanged behavior (STATUS cadence FSM, roadmap best-effort update, merge-back semantics, stall counter) are explicitly **not** re-tested here — see §5.

---

## 1. Risk register

Ranked severity × likelihood (H/M/L), highest first.

| # | Risk | Severity | Likelihood | Why it's plausible here |
|---|---|---|---|---|
| R1 | **Reclaim regresses to delete WORKLOG.** `reclaim_pre_tag_orphan` currently iterates `CYCLE_FILES` (HANDOFF, ARTIFACTS, WORKLOG) and unconditionally `remove_file`s each. The refactor's split (orphan-clean only HANDOFF+ARTIFACTS) requires narrowing this loop. A naive split that forgets to carve WORKLOG out re-introduces exactly the data-loss bug the refactor exists to fix. | Critical | High — the loop is a single `for name in CYCLE_FILES` today; carving one name out is an easy off-by-one |
| R2 | **Unauthored gate fires after partial HANDOFF/ARTIFACTS write.** If the gate check is accidentally placed after `write_cycle_files` synthesizes HANDOFF/ARTIFACTS (instead of before), a refusal leaves a half-written cycle dir — the exact "atomicity gap" class the existing Bug #2 comments (finish_cycle.rs:262-286) already document. | Critical | Medium — ordering bugs are the single most common refactor mistake here; the file explicitly documents two prior atomicity gaps |
| R3 | **L3 exemption too broad.** The exempt path must be exactly the *active* cycle's own `__threads__/<slug>/cycles/cycle-NNN/WORKLOG.md`. A path-prefix or filename-only match (`ends_with("WORKLOG.md")`) would silently exempt *every* topic's WORKLOG, or a *stale* cycle's WORKLOG, defeating the honesty gate for unrelated untraced files. | Critical | Medium — `assert_clean_working_tree` currently has zero exemptions (:775-802); adding the first one is exactly where scope-creep bugs land |
| R4 | **Unauthored gate uses wrong error type.** Spec requires `UmbodError::Refused` (exit 7), not the fallback `E_INTERNAL` (exit 15). A raw `anyhow!(...)` without the typed wrap silently degrades the CLI contract (scripts branching on exit codes break). | High | Medium — easy to write `bail!("worklog is empty")` instead of `Err(UmbodError::Refused(...).into())` |
| R5 | **Template drift between begin-write and finish-compare.** If `finish-cycle`'s "byte-equal to freshly-rendered template" check re-renders via a *different* code path than begin-cycle, any parametrization mismatch (wrong `cycle_n`, wrong slug) makes the gate never fire (false negative — silent regression of the old bug) or always fire (false positive — blocks every legitimate finish). | High | Medium — two call sites sharing one template is precisely where drift creeps in if the helper isn't actually shared |
| R6 | **Resumed-cycle re-templating clobbers work.** `begin-cycle`'s template-render step is guarded by `!resumed`, but the guard could be applied to the wrong arm of the `(orphan, resume, abort_prior)` match (begin_cycle.rs :234-265) — silently overwriting an agent's in-progress WORKLOG with a blank template on a begin-cycle re-invocation. | Critical | Medium — the match already has multiple arms with subtle "no orphan but resume passed" semantics |
| R7 | **Old bug reintroduced under a new name.** The literal old failure mode (WORKLOG content lost between authoring and cycle-seal) becomes newly possible again via: seal path re-reading a stale in-memory copy instead of the on-disk file, or `write_cycle_files` defaulting to empty bytes on a dangling reference. | Critical | Low-Medium — mechanical, but exactly the invariant the whole refactor exists to protect; must have an explicit regression guard |
| R8 | **`write_cycle_files` no longer creates WORKLOG but still lists it in `CYCLE_FILES`/hash order.** If the seal step forgets to include WORKLOG in `compute_cycle_dir_hash`, or double-hashes it, cycle-immutability drift detection silently stops covering WORKLOG tampering post-seal. | High | Low — `CYCLE_FILES` is a shared const consumed by hash + reclaim + commit-staging, so mostly self-fixes, but the seal step must run before the hash is computed |
| R9 | **Seal (`set_readonly`) races the unauthored-gate re-read.** The gate re-reads WORKLOG bytes for the equality check; read must still succeed on a previously-sealed retry (read-only ≠ unreadable), so the gate must open the file read-only, not for writing. | Medium | Low |
| R10 | **Stale permissions on resume.** If abort/resume paths don't fully re-render, a resumed cycle's WORKLOG could inherit a crashed run's mode, breaking the "writable" contract (agent can't edit). | Medium | Low |
| R11 | **10-file mechanical churn hollows out assertions.** Patching the 10 flag-touching test files to drop `--worklog` could leave tests passing while silently testing nothing (e.g. asserting `WORKLOG.md` exists without asserting content provenance). | Medium | Medium — 10 files is a lot of churn, exactly where assertions get hollowed out during a global find-replace |
| R12 | **Reclaim/gate ordering.** Reclaim runs before the L3 gate (:275-286); the unauthored gate runs inside `write_cycle_files`'s replacement (after reclaim). WORKLOG must land untouched through the whole sequence. | Medium | Low |

---

## 2. Question-first test matrix

Each row: **Q** = the question the test answers. **Scenario** = fixture setup. **Signal** = the single observable that flips pass→fail for a real defect. **Retires** = risk # from §1. Rows marked **[EXCLUDED — tautological]** are named and rejected with the reason, not silently omitted.

### 2a. begin-template

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| Does a fresh `begin-cycle` write `WORKLOG.md` into the new cycle dir, writable, before any agent edit? | Fresh topic, no orphan, `run_begin_cycle`. | `cycle_dir.join("WORKLOG.md").is_file()` AND (unix) `mode & 0o777 == 0o644`. | baseline for R5/R6 |
| Does the rendered template contain the slug and cycle number the caller asked for? | Two topics `alpha`/`beta`; begin cycle 2 on `alpha` after seeding cycles 0-1. | Rendered body contains `alpha` / `cycle-002` marker; does NOT contain `beta`. | R5 |
| Is the fresh-write template **tracked from birth** — does `begin-cycle`'s own commit include `WORKLOG.md`? | Fresh begin-cycle; inspect git status of the new file. | `git status` shows `WORKLOG.md` clean/tracked immediately after `begin-cycle`, not untracked. | new invariant; feeds R2/R4 |
| Does `--resume` on an orphan **skip** re-templating (leave existing WORKLOG bytes untouched)? | Begin cycle 0; agent hand-edits `WORKLOG.md` to non-template content; simulate crash; `begin-cycle --resume`. | WORKLOG bytes after resume == bytes before resume (byte equality). | R6 (direct) |
| Does `--abort-prior`+fresh re-template correctly (no stale carryover)? | Begin cycle 0; hand-edit WORKLOG; `begin-cycle --abort-prior`. | New cycle dir's WORKLOG == freshly-rendered template bytes. | R6 (`--abort-prior` arm) |
| Two fresh begins for two topics at `cycle-000` — templates differ only in slug? | `begin-cycle` on `alpha` and `beta`, both first cycle. | Templates differ only in the slug/cycle substitution region; diff the rest byte-for-byte. | R5 (parametrization) |
| **[EXCLUDED — tautological]** "begin-cycle succeeds and the workspace still builds." | — | Would pass whether or not templating exists at all. | rejected |

### 2b. unauthored-gate

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| Does `finish-cycle` refuse when WORKLOG is byte-equal to the template (never touched)? | Fresh begin-cycle; do NOT edit WORKLOG; finish. | `Err` downcasts to `UmbodError::Refused`; `.exit_code() == 7`. | R4 (direct), R7 |
| Does `finish-cycle` refuse when WORKLOG is empty? | Fresh begin-cycle; truncate WORKLOG to zero bytes; commit; finish. | Same `Refused` assertion. | R4, R7 |
| Does `finish-cycle` **succeed** on a one-byte edit beyond the template (boundary)? | Fresh begin-cycle; append one char; commit; finish. | `run_finish_cycle` returns `Ok`. Paired boundary to the refusal tests — guards against an over-broad gate. | R4 boundary |
| Does the gate fire **before** any HANDOFF/ARTIFACTS byte hits disk? | Fresh begin-cycle; leave WORKLOG untouched; finish; expect refusal. | After `Err`: `!HANDOFF.exists()` AND `!ARTIFACTS.exists()`. Mirrors `finish_cycle_illegal_transition_writes_no_files` (:453-493). | R2 (direct) |
| Is the WORKLOG file itself left untouched by a refusal? | As above; snapshot bytes+mode before, diff after `Err`. | Bytes and mode identical pre/post refusal. | R2, R9 |
| Does the gate compare against the **cycle's own** template (not a stale/hardcoded one)? | Begin+finish cycle 0; begin cycle 1; leave cycle 1's WORKLOG at cycle 1's fresh template; finish cycle 1. | Cycle 1 finish refuses (compares vs cycle-1 template, not cycle-0 content). | R5 |
| Does a retried finish (reclaim path) still enforce the gate rather than skip it? | Fresh begin; leave WORKLOG blank; plant a pre-tag-orphan HANDOFF/ARTIFACTS pair; retry finish. | Second attempt with still-blank WORKLOG still refuses. | R12 |
| **[EXCLUDED — tautological]** "finish-cycle with an edited WORKLOG returns Ok with cycle==0." | — | Duplicates the pre-existing happy-path test `cmd_finish_cycle_per_cycle_open_flips_needs_pi_review` (:164-199). Fold "must still succeed" into the boundary test; don't clone the whole assertion set. | rejected |

### 2c. in-place-seal

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| After a successful finish, is WORKLOG mode `0o444` (same seal contract as HANDOFF/ARTIFACTS)? | Fresh begin; edit WORKLOG; finish. | `metadata().permissions().mode() & 0o777 == 0o444`. Descendant of `handoff_io_files_are_chmod_read_only_on_unix` (:150-167). | seal contract |
| Is the sealed WORKLOG's **content** exactly what the agent last wrote (no re-read/overwrite/re-render)? | Fresh begin; edit WORKLOG to a distinctive non-template string; finish. | Post-finish `fs::read(WORKLOG)` == the distinctive string verbatim. | R7 (direct) |
| Is the sealed WORKLOG **committed** in the close commit? | Fresh begin; edit; finish; inspect tag's tree (mirrors `cmd_finish_cycle_replay_from_git_via_tag` :595-627). | Tagged commit's tree contains WORKLOG.md with matching content. | baseline + R8 |
| Does `compute_cycle_dir_hash` cover the sealed WORKLOG (tamper detection still works)? | Fresh begin; edit; finish; hand-edit WORKLOG post-seal (relax mode, mutate, re-chmod). | `check_cycle_immutability` returns `ImmutabilityDrift`. Reuse `cycle_immutability_check_detects_worklog_edit` (:186-205) pattern. | R8 |
| **[EXCLUDED — tautological]** "WORKLOG.md exists after finish-cycle." | — | True before and after the refactor regardless of correctness; existence alone can't distinguish "sealed the agent's content" from "clobbered it". Must pair with the content-identity check. | rejected |

### 2d. L3-exemption

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| Does L3 now **pass** with an uncommitted, agent-edited active-cycle WORKLOG? | Fresh begin; edit WORKLOG in place; do NOT commit; finish (edit beyond template to avoid the unauthored gate). | Finish does not return the L3 untraced-files refusal naming WORKLOG.md. | R3 (positive) |
| Does an untraced file **elsewhere** (incl. a different topic's WORKLOG) still trip L3? | Fresh begin on `alpha`; scaffold `beta` with an uncommitted open-cycle WORKLOG; also leave `data/foo.txt` uncommitted; finish `alpha`. | Refusal names `data/foo.txt` (and/or `beta`'s WORKLOG). Reuse `finish_cycle_refuses_with_uncommitted_files` (:637-663) + a negative-control path. | R3 (negative) — highest-value new test |
| Does a **stale** cycle's uncommitted WORKLOG still trip the gate when finishing a later cycle? | Begin+finish cycle 0; begin cycle 1; relax cycle 0's WORKLOG + hand-edit it uncommitted; edit cycle 1's WORKLOG; finish cycle 1. | Refusal names cycle-0's WORKLOG, not cycle-1's. | R3 (keyed to active `cycle_n`, not `.../cycles/*/WORKLOG.md`) |
| Do the four existing L3 refusal paths still behave identically? | Re-run `finish_cycle_refuses_with_uncommitted_files`, `..._under_reports_prefix`, `..._under_roadmap_prefix`, `finish_cycle_allows_gitignored_files` (fixture-only change). | Byte-identical pass/fail to pre-refactor. | regression guard on R3 |
| **[EXCLUDED — tautological]** "L3 gate is still called before the flock." | — | Ordering fact not observable via black-box test without asserting a consequence — already covered by the atomicity tests in 2b. | rejected |

### 2e. reclaim-split

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| When a pre-tag orphan is reclaimed, are HANDOFF+ARTIFACTS unlinked but **WORKLOG left in place**? | Plant a pre-tag orphan where WORKLOG carries genuine agent content (distinct marker) and HANDOFF/ARTIFACTS carry stale markers. Retry finish. | WORKLOG bytes survive reclaim intact (distinguish "never touched" from "removed then recreated"). | R1 (most important test) |
| Does reclaim's read-only relaxation apply only to HANDOFF/ARTIFACTS, never destructively to WORKLOG? | Plant orphan with WORKLOG at `0o444` + genuine content. Retry finish. | Retry succeeds; final sealed WORKLOG content == pre-crash authored content. | R1, R9 |
| Is every file removal during reclaim **logged**? | Plant orphan (HANDOFF+ARTIFACTS present); capture stderr around reclaim; retry finish. | Log names the removed paths (HANDOFF.md, ARTIFACTS.md). New capability (today's reclaim has zero logging). | "removal is logged" requirement |
| Does `pre_tag_orphan_engaged` return **false** for a fresh, never-crashed cycle (WORKLOG present, H/A absent)? | Fresh begin-cycle (the now-normal state); exercise the predicate. | Returns `false` — a fresh cycle must NOT be misdiagnosed as an orphan merely because WORKLOG exists. The old `any_file_exists` predicate is invalidated by WORKLOG now always existing pre-crash. | **Critical — the sharpest new edge**, folded into R1's family |
| Does `finish_cycle_does_not_reclaim_tagged_cycle` (mutual exclusion) still hold? | Re-run existing test (:1284-1318), fixture-only change. | Byte-identical pass/fail. | regression guard |
| **[EXCLUDED — tautological]** "reclaim doesn't panic." | — | Absence-of-panic is not evidence of data-preservation; every test above implies non-panic. | rejected |

### 2f. end-to-end / regression

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| Full lifecycle: begin → edit WORKLOG in place → finish (no `--worklog` anywhere) → tag → replay reproduces edited content. | Drive `run_begin_cycle`, `fs::write` the edit onto the returned cycle dir's WORKLOG, commit, `run_finish_cycle` with a no-`worklog_file` `FinishCycleArgs`. | Tag's tree contains WORKLOG.md with the edited content. | integration over R1-R8 |
| Does removing `--worklog` remove the field from `FinishCycleArgs`/`Command::FinishCycle` (compile-level), not just make it ignored? | The test suite no longer compiles with the old helper signature. | Crate fails to build if any call site still threads a worklog path. | R11 |
| Two-cycle sequence: cycle 1's template does not pick up cycle 0's content. | Begin+finish cycle 0 with distinctive content; begin cycle 1. | Cycle 1's fresh WORKLOG == template, byte-for-byte; none of cycle 0's content. | R5, R6 |

### 2g. "the old bug is now impossible" guard (dedicated master pin)

| Q | Scenario | Signal | Retires |
|---|---|---|---|
| If the agent authors substantial WORKLOG content in place (no external file anywhere), does that exact content survive into the sealed, tagged, committed file — with zero intermediate copy able to diverge? | Begin-cycle; write a large, timestamped, idiosyncratic WORKLOG body directly to the cycle dir path (never anywhere else); commit; finish; assert byte-identity at three checkpoints: (a) pre-finish, (b) sealed on disk, (c) blob in the tagged commit's tree. | All three byte-identical. Falsifies the old copy-step failure precondition by removing the separate location entirely. | R7 (master pin) |

---

## 3. Fixtures strategy

**Reuse aggressively — the `tests/cmd_finish_cycle.rs` harness barely changes shape.**

- `init_repo_with_main_commit`, `scaffold_topic_in_main`, `write_test_gitignore`, `commit_workdir`, `checkout_topic_branch`, `finish_args` — keep working; only `finish_args` loses its `worklog: &Path` parameter.
- `write_worklog(dir)` (writes a gitignored scratch `worklog.md` at project root) is **retired** as "the thing finish-cycle reads." Replace with `edit_worklog_in_place(cycle_dir, body)` = `fs::write(cycle_dir.join("WORKLOG.md"), body)` against the path `run_begin_cycle` already returns — a *simplification* that also removes the `.gitignore` entries (`worklog.md`, `worklog*.md`, `wl.md`) that existed only to hide the scratch file from the L3 gate. Delete those dead `.gitignore` lines.
- `plant_pretag_orphan_cycle_dir` (:1175-1193) must be reshaped: plant HANDOFF+ARTIFACTS as stale (distinct marker) **and WORKLOG as a genuinely-authored pre-crash body** (different marker), so tests assert "H/A nuked, W survived" in one shot. Single most important fixture change — enables the R1 test.
- **Simulating a crashed finish:** no new mechanism — hand-construct the cycle dir + chmod 0o444, skip close-commit/tag, optionally hand-edit STATUS uncommitted.
- **"No HANDOFF/ARTIFACTS on refusal":** reuse `finish_cycle_illegal_transition_writes_no_files` (:453-493) assertion shape, triggered by leaving WORKLOG untouched.
- **Seal 0444 + committed:** reuse `handoff_io_files_are_chmod_read_only_on_unix` (:150-167) + `cmd_finish_cycle_replay_from_git_via_tag` (:595-627).
- **`tests/precommit_e2e.rs`'s `seal_cycle` (:487-538)** already writes WORKLOG as a tracked in-cycle file — the closest model for the new begin-cycle template step; needs no change.

**Newly written:**
1. A test helper that asserts byte-equality against the *real* `render_worklog_template(slug, cycle_n)` output (don't hardcode template prose that will drift).
2. `edit_worklog_in_place` helper.
3. A negative-control multi-topic L3 fixture (two live topics + cross-topic uncommitted WORKLOG) for the R3 negative test — no existing test scaffolds two live topics.
4. A stderr/log-capture assertion helper for the "removal is logged" reclaim test (check `cmd_doctor.rs`/`ux_errors_summaries.rs` for an existing stderr-capture pattern first).

**The 10 flag-touching files** (`cmd_abort_cycle`, `cmd_dashboard`, `cmd_finish_cycle`, `cmd_identity`, `cmd_next_begin_flow`, `commit_format`, `cycle_immutability`, `handoff_io`, `roadmap_integration`, `validate_checks`): delete the `worklog_file`/`worklog` field/arg; where the test's actual point is unrelated to WORKLOG (commit format, roadmap status, identity, dashboard), replace the plumbing with a trivial `edit_worklog_in_place(cycle_dir, "content")` so the fixture produces a valid (non-template, non-empty) WORKLOG and doesn't trip the unauthored gate as a side effect. **Hazard (R11):** do not let this churn silently delete the assertion each file exists to make.

---

## 4. Coverage-gap closure

**Would have caught the original bug?** Yes:
- **§2g master pin** — three-checkpoint byte-identity would have failed under the old copy design if the copy step broke; now structurally impossible (no separate copy step).
- **§2b empty/template refusal** — catches the degenerate form (empty/untouched WORKLOG slipping through), which the old design had zero protection against (`fs::read(args.worklog_file)` copied whatever, no emptiness check).
- **§2e `pre_tag_orphan_engaged` false-positive test** — catches the *new* variant: a naive reclaim-split that leaves the orphan predicate on `any_file_exists` would nuke every fresh cycle's WORKLOG.

**Per-leaf ownership:**

| Risk | Owning test(s) |
|---|---|
| R1 | §2e rows 1, 2 |
| R2 | §2b rows 4, 5 |
| R3 | §2d rows 1-3 |
| R4 | §2b rows 1, 2 |
| R5 | §2a rows 2, 5, 6; §2b row 6 |
| R6 | §2a rows 4, 5 |
| R7 | §2g; §2c row 2 |
| R8 | §2c row 4 |
| R9 | §2b row 5; §2e row 2 |
| R10 | **gap** — fold a mode-bit (0o644) assertion into §2a row 4 (`--resume`) |
| R11 | §2f row 2 (compile-level) + manual review of the 10 reshaped files (not test-automatable — flag to reviewers) |
| R12 | §2b row 7 |
| fresh-cycle-misdiagnosed-as-orphan | §2e row 4 |

No risk fully unowned. R10 needs one added assertion; R11 is a code-review concern, called out rather than faked with coverage.

---

## 5. Anti-redundancy pass

**Reuse, don't duplicate:**
- STATUS cadence/FSM tests, merge-back tests, `--no-tag`/`--artifacts` tests are orthogonal to this refactor — run as-is (after the mechanical `finish_args` signature fix) as regression coverage; do not clone.
- `cycle_immutability.rs`'s five drift tests already parametrize over which file was tampered — do **not** add a sixth "WORKLOG immutability" test; only its `finalize_cycle` fixture needs the field removal.

**Parameterize instead of clone:**
- Fold the three "L3 refuses on X prefix" tests + the new cross-topic-WORKLOG negative control into one table-driven test over `(path, expected_in_message)` tuples.
- Merge the begin-template "right slug/cycle" + "two topics differ only in slug" checks into one parameterized test over `[(topic, cycle_n)]`.
- Keep the §2g master pin's three checkpoints in **one** test function with three sequential asserts on the same captured content variable (they are causally sequential; splitting obscures which stage regressed).
