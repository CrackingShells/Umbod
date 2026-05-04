# ref_verifier_mandate

**Goal**: Author `references/verifier-mandate.md` — the prompt template for the drift-check verifier sub-agent that the main thread dispatches before `wkas finish-cycle`.
**Pre-conditions**:
- [ ] Branch `task/ref-verifier-mandate` from `milestone/working-async-skill`
- [ ] `skill_md` leaf scaffolded references directory
**Success Gates**:
- ✅ `references/verifier-mandate.md` exists, ~80–120 lines
- ✅ Includes a copy-pasteable prompt template the main agent dispatches to a sub-agent
- ✅ Defines the verifier's three possible verdicts (aligned / minor concern / drift detected) with required rationale shape
- ✅ Specifies what files the verifier must read (INTENT, latest roadmap state, prior HANDOFF, current cycle WORKLOG-in-progress)
- ✅ Specifies what the verifier must NOT do (no execution, no edits, no extra research)
**References**: [R01 §Team-leader methodology / §Verifier sub-agent](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author verifier-mandate.md

**Goal**: Write the mandate + prompt template.

**Implementation Logic**:
1. Sections:
   - **Why a verifier**: brief rationale — drift detection is cheap, high-leverage, and can't be reliably done in-context by the main agent (it is the one who introduced any drift).
   - **Mandate**: the verifier reads context, judges alignment, returns a structured verdict. It does NOT execute work, does NOT edit any file, does NOT do additional research. Its only output is a one-page verdict.
   - **Inputs the verifier must read** (in order):
     1. `INTENT.md` — the assignment
     2. `__roadmap__/<topic>/` (if present) — the formal task graph
     3. The most recent `cycles/cycle-(N-1)/HANDOFF.md` — what the prior cycle promised
     4. The current cycle's `WORKLOG.md` (in progress) — what the agent has done so far
     5. Any artifacts produced this cycle (paths supplied via the dispatch context)
   - **Verdict format** (the verifier returns exactly this):
     ```
     verdict: <aligned | minor-concern | drift-detected>
     rationale: <one paragraph>
     evidence: <bulleted file:line citations supporting the rationale>
     recommended_action: <one of: proceed | self-correct: <what> | escalate: <why>>
     ```
   - **Prompt template** (copy-pasteable for the main agent to dispatch):
     ```
     You are a verifier sub-agent for an asymmetric human↔LLM async work cycle.
     Your only job: read the listed inputs and return a verdict on whether the
     current cycle's work has drifted from the topic's INTENT and prior cycle's
     promised next-decision. Do NOT execute work, do NOT edit files, do NOT
     research beyond the listed inputs.

     Topic: <slug>
     Cycle: <N>
     Inputs to read:
       - <path to INTENT>
       - <path to roadmap if present>
       - <path to prior HANDOFF if present>
       - <path to current WORKLOG>
       - <paths to current artifacts>

     Output exactly one verdict block in the format specified in
     `references/verifier-mandate.md`.
     ```
   - **How the main agent uses the verdict**:
     - `aligned` → proceed to `wkas finish-cycle`. Include verdict in HANDOFF.
     - `minor-concern` → optionally self-correct in this cycle, include corrected verdict in HANDOFF, then `wkas finish-cycle`.
     - `drift-detected` → either self-correct and re-run the verifier, OR `wkas finish-cycle --outcome escalated --escalation-reason "verifier drift: <one-line>"`.
   - **Cost discipline**: one verifier dispatch per cycle (not per sub-task). Re-run only after a substantive self-correction.

**Deliverables**: `skills/working-async/references/verifier-mandate.md` (~80–120 lines).
**Consistency Checks**: `grep -q 'Prompt template' skills/working-async/references/verifier-mandate.md && grep -q 'verdict:' skills/working-async/references/verifier-mandate.md` (expected: PASS)
**Commit**: `feat(working-async): write verifier-mandate reference`
