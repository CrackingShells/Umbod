# Honesty Contract

Traceability mandate. Every artifact has a commit hash; every claim has
a `[source:]` or `[assumption:]` tag; every report closes with what is
uncertain. This contract is a worker mandate — the main agent injects
§4 into every sub-agent dispatch so the contract travels with delegation.

## Contents

- 1. Why traceability is the contract
- 2. The traceability rule (commits + tags + uncertainty)
- 3. What every worker owes the cycle
- 4. Worker mandate (dispatch directive to inject into sub-agent prompts)
- 5. How the main agent uses it
- 6. Promote-to-Code triggers (when to escalate instead of commit-and-continue)
- See also

## 1. Why traceability is the contract

Asymmetric LLM↔PI cycles fail most when the agent confidently produces
work the PI cannot retrace. The two shapes of that failure are the same
failure mode at different scales:

- **Write-without-commit ≡ fabrication.** A file produced inside a
  sandbox or scratch dir and never committed is invisible to the
  verifier, has no replay path, and leaves no `git blame` for the PI.
  The HANDOFF reads as if work happened; the working tree disagrees.
- **Claim-without-source ≡ hallucination.** A factual assertion in a
  report or HANDOFF that carries no `[source: ...]` or
  `[assumption: ...]` tag has no provenance the verifier can re-read.
  The polish of the prose hides the absence of evidence.

The honesty contract makes both visible: artifacts must trace to commit
hashes, claims must trace to tags, and uncertainty must be declared.
The `umbod finish-cycle` L3 gate (§5) is the structural enforcer for
the commit half; the claim-tagging rules below are the discipline for
the assertion half.

## 2. The traceability rule

**Every claim has a source; every artifact has a hash.**

- **Files produced are committed** via the `committing-changes` skill —
  one commit per logical change; never batch unrelated changes; never
  leave untraced files in the working tree at `finish-cycle` time
  (`umbod finish-cycle` will refuse — see §5).
- **Claims in reports are tagged** `[source: <path>]` (verifiable file)
  or `[assumption: <reason>]` (declared, unverifiable assumption). No
  untagged factual claims. Opinions, plans, and questions need no tag —
  factual assertions about the world, the codebase, the data, or prior
  PI input do.
- **Reports close with "What I am uncertain about"** — write "No
  significant uncertainties this cycle." if empty, but never omit the
  section. Surface gut-feel doubts, suspected gaps in the brief, and
  alternative interpretations the agent considered and rejected.

Examples:

> The CRP-X cysteine pattern matches the canonical inhibitor-cystine-knot
> motif `[source: __reports__/crp-structure-function/r02-architecture.md]`.

> The binding-assay concentration range will be 1 nM to 10 µM
> `[assumption: collaborator B's prior assays in this family used the
> same range; PI has not confirmed for this target]`.

If the agent cannot produce either tag for a claim, the claim is removed
or rewritten as a question via `umbod ask`.

## 3. What every worker owes the cycle

A worker is any actor producing work during the cycle: the main thread,
sub-agents dispatched by the main thread, and any sub-sub-agents those
spawn. The contract applies symmetrically.

| Worker | Owes |
|---|---|
| Sub-agent that writes files | Commit them before returning. |
| Sub-agent producing a structured result | Every factual claim tagged per §2. |
| Main thread integrating sub-agent results | Verify tags survived integration; commit the integration. |

If the work decomposes naturally into a roadmap (a multi-leaf graph,
≥3 leaves or multi-cycle scope), use the `managing-roadmaps` skill —
its BFS execution gives you 1-leaf-step ≡ 1-commit *for free*.
Honesty-contract is the catch-net for non-roadmapped work (small
one-shot tasks, team-leader integration steps, ad-hoc sub-agent calls).

## 4. Worker mandate

When dispatching a sub-agent (via Task / Agent tool), include this
directive verbatim in the prompt:

> Operate under the umbod honesty contract: read
> `umbod/references/honesty-contract.md` for the traceability
> rules (commits, claim-tagging, uncertainty closure). Use the
> `committing-changes` skill for commit messages. Commit every file you
> produce before returning to the main thread; do not leave untraced
> files in the working tree.

This is a **dispatch directive**, not an inline copy of the rules. The
sub-agent reads honesty-contract.md fresh on dispatch and the
`committing-changes` skill via its own Skill tool — so any update to
either propagates automatically to every future dispatch with no
prompt-template churn.

## 5. How the main agent uses it

- Read this file once per cycle (it's small; subsequent cycles read
  from the cache).
- Include the §4 dispatch directive in every sub-agent prompt.
- **Run `git status` and commit every non-gitignored uncommitted file**
  (or remove if exploratory) before `finish-cycle`. The L3 gate refuses
  on untraced working-tree state — see `umbod-patterns.md` §4. The gate
  is the structural enforcer that makes this rule load-bearing in code.

## 6. Promote-to-Code triggers

Escalate (do not continue working in async mode) when any of these holds.
Write the trigger verbatim into `--escalation-reason`:

| Trigger | Example |
|---------|---------|
| Tight back-and-forth needed within one cycle that async can't support | Iterative debugging that needs PI eyes between every attempt. |
| Hard deadline within the next cycle window | Submission due before the next cycle begins. |
| Irreversible action required | Delete production data, send public communication, publish a release. |
| Tooling the async runtime can't run | Interactive UIs, GUI debuggers, secret-prompted ops. |
| Conceptual decision the PI has deferred multiple cycles | Combine with the stall counter (`folder-spec.md` §5); escalate before the stall fires so the PI sees the trigger explicitly. |

After escalating, the agent stops. Producing additional artifacts past
the escalation point dilutes the signal the PI is being asked to act on.

Anti-pattern this guards against: if a cycle's bottleneck is a
conceptual decision the PI has not made, do NOT produce more
progress-shaped artifacts around it. Plausible work around an
unresolved decision commits the PI to an answer they never gave, buries
the open question under prose, and burns cycles the stall counter is
meant to brake.

**Operational test** — before substantive work, ask: "is the next
useful step a thing I can do, or a thing I need a decision on?" Then
choose the right shape:

- **"Decision pending, but I can still produce useful work"** → `umbod
  ask -t <topic> "..."` (soft; default). The question is recorded for PI
  steering, the topic stays `active`, and the cycle continues on the
  branches that don't depend on the answer. This is the dominant
  shape: most steering questions do not justify halting the entire
  topic.
- **"I cannot proceed without an answer"** → `umbod ask -t <topic> "..."
  --hard` (or end the cycle with `umbod finish-cycle --outcome
  blocked-on-questions`, or `--outcome escalated` for a higher-level
  problem). Hard ask does not flip any STATUS field — it makes `umbod
  next` exclude the topic from selection (a derived check on open hard
  questions, `folder-spec.md` §5) until the PI answers.
- **"That question I asked is now stale or wrong"** → `umbod ask -t
  <topic> --revise -i <Q-NNN> "..."` to correct the prompt/priority in
  place, or `--withdraw -i <Q-NNN>` to retract it outright. Both are
  open-only (refused on an answered/dismissed question) and agent-side
  — no PI branch gate. This is the self-correction counterpart to the
  PI's own `umbod answer --dismiss`, which the PI uses on a question it
  judges moot (`../scripts/umbod/docs/cli.md` "umbod answer").

Picking the wrong shape is itself a failure mode: filing every
question as `--hard` halts cycles unnecessarily and trains the PI to
ignore the blocking signal; filing every question as soft and then
proceeding to fabricate progress around it reproduces the anti-pattern
this section names.

## See also

- `verifier-mandate.md` — same dispatch-directive pattern at §5
- `cycle-protocol.md` §6 — when in the cycle this contract fires
- `umbod-patterns.md` §4 — the finish-cycle L3 gate semantics
- The `managing-roadmaps` skill — structural 1-step-1-commit enforcer
  for decomposed work
- The `committing-changes` skill — commit-message discipline
