# B-0 Test-Definition Report

**Goal**: Produce a risk-driven test-definition report (via `/writing-reports`) that derives the representative scenarios for the skill — cold-start, mid-flight, non-`main` PI branch, and the assumed-intent hazard — before any prose is authored.
**Pre-conditions**:
- [ ] `doctor.md` (A-2) is done — the preflight surface the test matrix exercises exists
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ A test-definition report exists under `__reports__/working-async-setup/` with a risk-driven test matrix and fixtures strategy [static]
- ⬜ The matrix explicitly covers: cold-start (no `wkas` history), mid-flight (existing closed cycle vs empty INTENT), non-`main` PI branch, and an assumed-intent probe (skill must refuse to invent topic/INTENT/cadence) [static]
- ⬜ The report names the fixtures (throwaway git repo) and the verb-drift injection case (`wkas next --explain`) used downstream by evals (B-2) [static]
**References**: [Approved plan §Development methodology · step 2](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — test-definition replaces hand-waved "evals-first"; the cold-start/mid-flight/non-main sketch is a hypothesis to investigate · [KT usd-bio v1 §Pain Points, §Open Questions](../../../../__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — the topic-state ambiguity and assumed-input hazards · `/writing-reports` (test-definition type)

## Step 1: Author the test-definition report

**Goal**: Use `/writing-reports` to produce the risk-driven test matrix + fixtures strategy that seeds the evals and baseline.

**Implementation Logic**:
Invoke the `/writing-reports` skill in its `test-definition` mode. Derive — not assert — the representative scenarios from the two KT reports' documented hazards:

1. Risk register: prompt↔CLI verb drift; stale binary; assumed (not elicited) PI intent; topic-state ambiguity (fresh vs mid-flight); non-`main` PI branch; autonomous-run permission trap; app-open dependency.
2. Test matrix: one row per scenario with the observable pass/fail signal (e.g. cold-start → skill runs A0–A10 eliciting each input; assumed-intent → skill refuses to author INTENT/topic/cadence unprompted; verb-drift → A7 rejects an injected `wkas next --explain`; non-main → skill sets `wkas.pi.branch` and does not fail with `must run on 'main'`).
3. Fixtures strategy: throwaway git repo seeded for each state; how the live `wkas --help` surface is captured.

Save under `__reports__/working-async-setup/` using the round-versioned naming the skill prescribes. This rigorously derives the scenarios the skill-creator evals (B-2) consume.

**Deliverables**: `__reports__/working-async-setup/00-test_definition_v0.md` (risk register, test matrix, fixtures strategy, verb-drift injection case)
**Consistency Checks**: `test -f __reports__/working-async-setup/00-test_definition_v0.md && grep -qiE 'cold.?start|mid.?flight|assumed.?intent|pi.?branch' __reports__/working-async-setup/00-test_definition_v0.md` (expected: PASS)
**Commit**: `docs(wkas-async-setup): add test-definition report deriving setup-skill scenarios`
