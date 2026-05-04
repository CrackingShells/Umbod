# ref_honesty_contract

**Goal**: Author `references/honesty-contract.md` — invariants the LLM must respect when authoring cycle artifacts: claim-tagging, uncertainty disclosure, escalation triggers, "promote-to-Code" criteria.
**Pre-conditions**:
- [ ] Branch `task/ref-honesty-contract` from `milestone/working-async-skill`
- [ ] `skill_md` leaf scaffolded references directory
**Success Gates**:
- ✅ `references/honesty-contract.md` exists, ~80–150 lines
- ✅ Lists the claim-tagging rules (`[source: …]` and `[assumption: …]`)
- ✅ Mandates an "what I am uncertain about" section in every report
- ✅ Defines the four cycle outcomes precisely and when each applies
- ✅ Lists promote-to-Code triggers
- ✅ Explicit warning against "progress-shaped output around a deferred PI decision"
**References**: [R01 §honesty-contract.md](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author honesty-contract.md

**Goal**: Write the contract.

**Implementation Logic**:
1. Sections (in order):
   - **Why this contract exists**: asymmetric LLM↔PI cycles fail most when the agent confidently produces work that diverges from the brief. This contract is the agent's self-imposed discipline against that failure mode.
   - **Claim-tagging**: every factual claim in any report or HANDOFF must carry either `[source: <path-or-url>]` (provenance from a file or URL the verifier can re-read) or `[assumption: <reason>]` (the agent is asserting it without external grounding; reason explains why). No untagged factual claims.
   - **Uncertainty section**: every report ends with a "what I am uncertain about" section, even if the content is "no significant uncertainties this cycle." Empty is permitted; missing is not.
   - **Cycle outcome discipline**:
     - `open` — routine cycle, more work next time. Default.
     - `proposed-resolution` — the topic is complete in the agent's judgement. Set `proposed_resolution: true` in STATUS via `wkas finish-cycle`.
     - `blocked-on-questions` — open Q in QUESTIONS.md that the agent cannot answer from available context. The agent uses `wkas ask` mid-cycle to record the question; `wkas finish-cycle --outcome blocked-on-questions` exits the cycle.
     - `escalated` — promote-to-Code trigger met (see below). The agent does NOT continue producing work after escalating.
   - **Promote-to-Code triggers** (write the trigger into `--escalation-reason`):
     - Tight back-and-forth needed within one cycle that async can't support
     - Hard deadline within the next cycle window
     - Irreversible action required (delete production data, etc.)
     - Tooling the async runtime can't run (interactive UIs, GUI debuggers)
     - Conceptual decision the PI has deferred multiple cycles (combine with stall counter)
   - **Anti-pattern: progress-shaped output**: if a cycle's bottleneck is a conceptual decision the PI has not made, the agent does NOT produce more progress-shaped artifacts. It escalates or asks. Producing 30 pages of plausible work around an unresolved decision is the central failure mode the protocol exists to prevent.
   - **The verifier's role**: before `wkas finish-cycle`, the agent dispatches the verifier sub-agent (see `verifier-mandate.md`); a `drift detected` verdict triggers self-correction or escalation, never silent commit.

**Deliverables**: `skills/working-async/references/honesty-contract.md` (~80–150 lines).
**Consistency Checks**: `test $(grep -c '\[source:\|\[assumption:' skills/working-async/references/honesty-contract.md) -ge 2 && grep -q 'progress-shaped' skills/working-async/references/honesty-contract.md` (expected: PASS)
**Commit**: `feat(working-async): write honesty-contract reference`
