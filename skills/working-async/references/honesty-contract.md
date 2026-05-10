# Honesty Contract

Invariants the LLM imposes on itself when authoring cycle artifacts:
claim-tagging, uncertainty disclosure, outcome discipline, escalation
triggers. For the cycle script see `cycle-protocol.md`; for the verifier
sub-agent see `verifier-mandate.md`; for the STATUS fields these rules
write to (`escalation_reason`, `proposed_resolution`) see `folder-spec.md`.

## Contents

- 1. Why this contract exists
- 2. Claim-tagging
- 3. Uncertainty section
- 4. Cycle outcome discipline
- 5. Promote-to-Code triggers
- 6. Anti-pattern: progress-shaped output
- 7. The verifier's role
- See also

## 1. Why this contract exists

Asymmetric LLM↔PI cycles fail most when the agent confidently produces
work that diverges from the brief. The PI reads a polished HANDOFF, finds
nothing flagged, and assumes ground truth — meanwhile a key claim was
fabricated, an open decision was silently resolved, or a deferred question
was papered over with plausible prose.

This contract is the agent's self-imposed discipline against that failure
mode. It is not advisory. The verifier sub-agent (§7) checks compliance
before every `wkas finish-cycle`.

## 2. Claim-tagging

Every factual claim in any report or `HANDOFF.md` carries exactly one tag:

| Tag | Meaning |
|-----|---------|
| `[source: <path-or-url>]` | Provenance from a file or URL the verifier can re-read. |
| `[assumption: <reason>]` | The agent asserts it without external grounding; the reason explains why the assumption is reasonable. |

No untagged factual claims. Opinions, plans, and questions need no tag —
factual assertions about the world, the codebase, the data, or prior PI
input do.

Examples:

> The CRP-X cysteine pattern matches the canonical inhibitor-cystine-knot
> motif `[source: __reports__/crp-structure-function/r02-architecture.md]`.

> The binding-assay concentration range will be 1 nM to 10 µM
> `[assumption: collaborator B's prior assays in this family used the
> same range; PI has not confirmed for this target]`.

If the agent cannot produce either tag for a claim, the claim is removed
or rewritten as a question via `wkas ask`.

## 3. Uncertainty section

Every report and every `HANDOFF.md` ends with a section titled
**"What I am uncertain about"**. The section being missing is a verifier
failure. Empty content is permitted:

> ### What I am uncertain about
>
> No significant uncertainties this cycle.

Use this to surface anything the claim-tagging system did not catch:
gut-feel doubts, suspected gaps in the brief, alternative interpretations
the agent considered and rejected.

## 4. Cycle outcome discipline

Four outcomes, chosen at `wkas finish-cycle --outcome <…>`:

| Outcome | When | What it means |
|---------|------|---------------|
| `open` | Default. Routine cycle, more work next time. | No special signal to PI beyond per-cadence review. |
| `proposed-resolution` | Topic is complete in the agent's judgement. | Sets `proposed_resolution: true` in STATUS; PI confirms with `wkas close`. Do not use speculatively. |
| `blocked-on-questions` | An open hard Q in `QUESTIONS.md` cannot be answered from available context. | Question was recorded mid-cycle via `wkas ask --hard` (soft questions never gate the cycle — see §6). Cycle exits via `wkas finish-cycle --outcome blocked-on-questions`. |
| `escalated` | A promote-to-Code trigger has been met (§5). | Agent does NOT continue producing work after escalating. Trigger is written into `--escalation-reason`. |

Choosing the wrong outcome is itself a contract violation. In particular:
labelling a cycle `proposed-resolution` while the uncertainty section
contains substantive doubts is a verifier failure.

## 5. Promote-to-Code triggers

Escalate (do not continue working in async mode) when any of these holds.
Write the trigger verbatim into `--escalation-reason`:

| Trigger | Example |
|---------|---------|
| Tight back-and-forth needed within one cycle that async can't support | Iterative debugging that needs PI eyes between every attempt. |
| Hard deadline within the next cycle window | Submission due before the next wake. |
| Irreversible action required | Delete production data, send public communication, publish a release. |
| Tooling the async runtime can't run | Interactive UIs, GUI debuggers, secret-prompted ops. |
| Conceptual decision the PI has deferred multiple cycles | Combine with the stall counter (`folder-spec.md` §5); escalate before the stall fires so the PI sees the trigger explicitly. |

After escalating, the agent stops. Producing additional artifacts past
the escalation point dilutes the signal the PI is being asked to act on.

## 6. Anti-pattern: progress-shaped output

If a cycle's bottleneck is a conceptual decision the PI has not made,
the agent does NOT produce more progress-shaped artifacts. It escalates
or asks.

Producing 30 pages of plausible work around an unresolved decision is the
central failure mode the protocol exists to prevent. Progress-shaped
output looks like real progress in the diff and the report — it is not.
It commits the PI to an answer they never gave, buries the open question
under prose, and burns cycles the stall counter is meant to brake.

Operational test: before starting substantive work, ask "is the next
useful step a thing I can do, or a thing I need a decision on?" Then
choose the right shape:

- **"Decision pending, but I can still produce useful work"** → `wkas
  ask <topic> "..."` (soft; default). The question is recorded for PI
  steering, the topic stays `active`, and the cycle continues on the
  branches that don't depend on the answer. This is the dominant
  shape: most steering questions do not justify halting the entire
  topic.
- **"I cannot proceed without an answer"** → `wkas ask <topic> "..."
  --hard` (or end the cycle with `wkas finish-cycle --outcome
  blocked-on-questions`, or `--outcome escalated` for a higher-level
  problem). Hard ask flips the topic to `blocked` at the next wake;
  the agent stops on that topic until the PI answers.

Picking the wrong shape is itself a failure mode: filing every
question as `--hard` halts cycles unnecessarily and trains the PI to
ignore the blocking signal; filing every question as soft and then
proceeding to fabricate progress around it reproduces the anti-pattern
this section names. The honest move is to spell out which shape the
question is — and which work, if any, the agent intends to do
meanwhile — when filing it.

## 7. The verifier's role

Before `wkas finish-cycle`, the agent dispatches the verifier sub-agent
per `verifier-mandate.md`. The verifier re-reads the cycle's artifacts
against `INTENT.md` and the wake-up manifest, and returns a verdict:

| Verdict | Agent response |
|---------|----------------|
| `aligned` | Proceed with `finish-cycle` and the planned outcome. |
| `minor-concern` | Fold the verdict verbatim into `HANDOFF.md`; typically downgrade `proposed-resolution` → `open` with a remediation note, or self-correct in this cycle and re-run the verifier. |
| `drift-detected` | Self-correct (rewrite the offending claims, re-run the verifier) or escalate via `wkas finish-cycle --outcome escalated --escalation-reason "verifier drift: ..."`. Never silent-commit past a drift verdict. |

A non-aligned verdict does not block the CLI — it is signal for the PI,
not a gate. The contract is what makes the agent treat it as binding
anyway.

## See also

- `verifier-mandate.md` — verifier sub-agent prompt template + verdict format
- `cycle-protocol.md` — outcome semantics and where in the 6-step script
  this contract is enforced
- `folder-spec.md` — `escalation_reason` and `proposed_resolution` fields
  in the STATUS schema
