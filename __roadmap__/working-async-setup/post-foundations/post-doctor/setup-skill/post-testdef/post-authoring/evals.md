# B-2 Skill-Creator Evals + A/B Loop

**Goal**: Build skill-creator evals from the B-0 test matrix and run the Claude A/B loop, watching that the skill refuses to author INTENT/topic/cadence unprompted.
**Pre-conditions**:
- [ ] `authoring/` is done — SKILL.md + 3 references + INTENT template exist and pass the consistency gate
- [ ] `test-definition.md` (B-0) test matrix is available to seed the evals and baseline
**Success Gates**:
- ⬜ Skill-creator evals exist, seeded from the B-0 test matrix, and a baseline is recorded [run]
- ⬜ A fresh-instance (Claude B) run on the B-0 scenarios confirms the skill elicits — never invents — topic/INTENT/INBOX/cadence (assumed-intent hazard) [behavioral]
**References**: [Approved plan §Development methodology step 4 (Claude A/B loop)](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — refine with one instance, test with a fresh one; watch the elicit-not-invent behavior · [B-0 test-definition report](../test-definition.md) — the scenario source · [skill-creator] — evals harness

## Step 1: Build skill-creator evals from the test matrix

**Goal**: Encode the B-0 scenarios as skill-creator evals and record a baseline.

**Implementation Logic**:
Use the skill-creator evals harness to turn each B-0 test-matrix row into an eval case: cold-start, mid-flight, non-`main` PI branch, verb-drift injection, and the assumed-intent probe. Record a baseline pass/fail so iteration is measurable rather than asserted.

**Deliverables**: skill-creator eval cases for `working-async-setup` (one per B-0 matrix row); a recorded baseline result
**Consistency Checks**: `test -f skills/working-async-setup/evals/evals.json && python3 -c "import json,sys; d=json.load(open('skills/working-async-setup/evals/evals.json')); assert d['skill_name']=='working-async-setup'; assert len(d['evals'])>=5; sys.exit(0)"` (expected: PASS)
**Commit**: `test(wkas-async-setup): build skill-creator evals from the test-definition matrix`

## Step 2: Run the Claude A/B refinement loop

**Goal**: Refine the skill with one instance and validate with a fresh instance on the scenarios.

**Implementation Logic**:
Refine the artifacts with one Claude instance, then test with a fresh Claude instance on the B-0 scenarios. The load-bearing observation: the fresh instance must elicit topic/INTENT/INBOX/cadence and refuse to invent them — if it defaults any PI-creative input, that is an eval failure (the v0 root cause). Iterate the references/SKILL.md until the elicit-not-invent behavior holds and verb-drift is rejected.

**Deliverables**: refined `skills/working-async-setup/{SKILL.md, references/*, assets/*}` as needed; recorded A/B eval results showing the elicit-not-invent behavior holding
**Consistency Checks**: `test -f __reports__/working-async-setup/01-ab_eval_v0.md && grep -qiE 'elicit|never invent|refuse' __reports__/working-async-setup/01-ab_eval_v0.md` (expected: PASS)
**Commit**: `test(wkas-async-setup): run Claude A/B loop confirming elicit-not-invent behavior`
