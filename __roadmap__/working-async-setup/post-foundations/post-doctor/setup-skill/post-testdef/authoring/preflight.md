# preflight Reference

**Goal**: Author `references/preflight.md` — how to read `wkas doctor`, the per-verb `--help` verb-surface check, run-once pre-approval, and the app/runtime-liveness caveat.
**Pre-conditions**:
- [ ] `wkas doctor` (A-2) is live — preflight cites its real output and exit codes
- [ ] `test-definition.md` (B-0) is done — the stale-binary and verb-drift scenarios scope this reference
**Success Gates**:
- ⬜ `skills/working-async-setup/references/preflight.md` exists; TOC if > 100 lines [static]
- ⬜ It reproduces the 5-point pre-flight checklist (KT artifact F) and explains reading `wkas doctor` (exit 0 healthy / non-zero → rebuild per its STALE line) [static]
- ⬜ It includes the per-verb `wkas <verb> --help` exit-code surface check (verb-drift) and the run-once pre-approval + liveness caveat (autonomous-run permission trap) [static]
**References**: [KT usd-bio v1 §Artifact F (pre-flight checklist)](/Users/hacker/Documents/explore/async_work_style/__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — the 5-point gate · [Approved plan §A0, A9 and §Preflight decision](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — `wkas doctor` staleness, verb-surface validation, run-once pre-approval · [doctor.md (A-2)](../../../doctor.md) — the `wkas doctor` surface this reference reads

## Step 1: Author the doctor-reading and verb-surface checks

**Goal**: Write how to run `wkas doctor` and validate the verb surface per-verb.

**Implementation Logic**:
Create `references/preflight.md`. Document A0: `which wkas` exits 0, then `wkas doctor`; if STALE, rebuild per its message (`cargo install --path <source>`) and re-run until exit 0. Document the verb-surface check: for each `wkas` verb the routine prompt will use, run `wkas <verb> --help` and confirm exit 0 — a non-zero exit means the verb/flag does not exist on the installed CLI and the prompt must be corrected (kills the prompt↔CLI drift hazard, the cloned `wkas next --explain`). Reproduce the 5-point pre-flight checklist (KT artifact F): wkas on PATH; prompt verbs exist; target topic wake-eligible (`wkas next`/`wkas status`); app-open expectation matches cron slot; run-now once.

**Deliverables**: `skills/working-async-setup/references/preflight.md` (A0 doctor procedure; per-verb `wkas <verb> --help` exit-code check; the 5-point checklist)
**Consistency Checks**: `grep -qE 'wkas doctor' skills/working-async-setup/references/preflight.md && grep -qE 'wkas <verb> --help|--help' skills/working-async-setup/references/preflight.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): author preflight doctor-reading and verb-surface checks`

## Step 2: Author run-once pre-approval and liveness caveat

**Goal**: Document A9 run-once pre-approval and the app/runtime-liveness warning.

**Implementation Logic**:
Add to `references/preflight.md`: A9 — trigger one immediate run after scheduling to pre-approve the tool prompts a non-interactive cron run cannot answer, and to observe a test cycle to completion. Add the liveness caveat: scheduled tasks fire only while the runtime/app is live; overnight slots silently defer to next launch — warn the PI when the chosen cron slot is overnight. These defend the autonomous-run permission trap and the app-open dependency from the KT pain points.

**Deliverables**: `skills/working-async-setup/references/preflight.md` (A9 run-once pre-approval; app/runtime-liveness caveat with overnight warning)
**Consistency Checks**: `grep -qiE 'run.?once|run now|pre-approv' skills/working-async-setup/references/preflight.md && grep -qiE 'liveness|overnight|app.?open' skills/working-async-setup/references/preflight.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): add run-once pre-approval and liveness caveat to preflight`
