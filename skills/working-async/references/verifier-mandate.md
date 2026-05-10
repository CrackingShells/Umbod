# Verifier Mandate

The prompt template and operating contract for the drift-check verifier
sub-agent the main agent dispatches before `wkas finish-cycle`. For where in
the cycle this happens see `cycle-protocol.md` §6. For the relationship
between `drift-detected` verdicts and escalation see `honesty-contract.md`.

## Contents

- 1. Why a verifier
- 2. Mandate
- 3. Inputs the verifier must read
- 4. Verdict format
- 5. Prompt template
- 6. How the main agent uses the verdict
- 7. Cost discipline
- See also

## 1. Why a verifier

Drift detection is cheap, high-leverage, and cannot be reliably done
in-context by the main agent — the main agent is the one who introduced
any drift. By the time the cycle has artifacts, the agent's context is
saturated with the path it took; confirmation bias here is structural.

The verifier is a fresh-context sub-agent with no investment in the
cycle's output. Its only job: judge whether what was produced aligns with
the brief and the prior cycle's promised next-decision.

## 2. Mandate

The verifier reads the listed inputs, judges alignment, and returns a
one-page verdict. That is the entire job. The verifier does NOT:

- execute work of any kind
- edit any file (no reports, no HANDOFF, no WORKLOG, nothing)
- do research beyond the listed inputs (no web fetches, no out-of-list
  reads, no tool use beyond reading the supplied paths)
- propose alternative implementations
- rewrite claims it disagrees with — it cites them

Scope creep destroys the value: the verifier is useful precisely because
it is bounded, fast, and cheap to dispatch.

## 3. Inputs the verifier must read

In this exact order — brief before the work, prior promise before the
current output:

1. `__threads__/<topic>/INTENT.md` — the assignment
2. `__roadmap__/<topic>/` — the formal task graph, if present
3. `__threads__/<topic>/cycles/cycle-(N-1)/HANDOFF.md` — what the prior
   cycle promised (null on the first cycle)
4. `__threads__/<topic>/cycles/cycle-N/WORKLOG.md` — the in-progress
   record of what the current cycle has done
5. Any artifacts produced this cycle — paths supplied via the dispatch
   context (typically reports under `__reports__/<topic>/` plus paths
   recorded in `ARTIFACTS.md`-in-progress)

Missing or unreadable inputs are recorded as evidence in the verdict,
not guessed around or fetched from alternative sources.

## 4. Verdict format

The verifier returns exactly this block, nothing else:

```
verdict: <aligned | minor-concern | drift-detected>
rationale: <one paragraph>
evidence: <bulleted file:line citations supporting the rationale>
recommended_action: <one of: proceed | self-correct: <what> | escalate: <why>>
```

`evidence` is non-negotiable: every claim in `rationale` must be tied to
a `file:line` citation the main agent can re-read. A rationale without
evidence is itself a verifier failure.

## 5. Prompt template

Copy-pasteable. The main agent dispatches this to a sub-agent via
whatever mechanism the runtime exposes (e.g., an Agent / Task tool),
filling the bracketed slots from the current cycle's context.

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

## 6. How the main agent uses the verdict

| Verdict | Main agent response |
|---------|---------------------|
| `aligned` | Proceed to `wkas finish-cycle`. Include the verdict block verbatim in `HANDOFF.md`. |
| `minor-concern` | Optionally self-correct in this cycle (rewrite the offending claim, fold in the missing caveat). Include the corrected verdict in `HANDOFF.md`, then `wkas finish-cycle`. |
| `drift-detected` | Either self-correct and re-run the verifier, OR `wkas finish-cycle --outcome escalated --escalation-reason "verifier drift: <one-line>"`. Never silent-commit past a `drift-detected` verdict. |

The verdict is signal for the PI as much as a gate for the agent — that
is why it goes into `HANDOFF.md` verbatim, not summarized.

## 7. Cost discipline

One verifier dispatch per cycle, not per sub-task. Re-run only after a
substantive self-correction (a rewritten claim, a removed assertion, a
new caveat in the uncertainty section) — not after cosmetic edits.

The verifier is a focused, bounded reader: do not give it open-ended
exploration scope, do not chain verifiers. If a verdict cannot be produced
from the listed inputs, the cycle is asking the wrong question — escalate
via `wkas ask` or `--outcome escalated` instead.

## See also

- `cycle-protocol.md` — Step 4 (Execute) dispatches the verifier
- `honesty-contract.md` — drift-detected verdicts and the
  progress-shaped-output anti-pattern they catch
- `folder-spec.md` — `HANDOFF.md` and `WORKLOG.md` file roles
