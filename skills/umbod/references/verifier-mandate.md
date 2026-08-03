# Verifier Mandate

The operating contract for the drift-check verifier sub-agent the main
agent dispatches before `umbod finish-cycle`. For where in the cycle this
fires see `cycle-protocol.md` §6. For the relationship between non-aligned
verdicts and escalation see `honesty-contract.md`.

## Contents

- 1. Why a verifier
- 2. Mandate
- 3. What to inspect
- 4. Verdict block
- 5. Dispatch directive
- 6. How the main agent uses the verdict
- See also

## 1. Why a verifier

The verifier is the cycle's **senior reviewer**: a fresh-context sub-agent
that holds the cycle's work to a bar before it escalates to the PI. The
PI's attention is the scarce resource the whole async loop is built
around; the verifier exists so the PI never has to be the first reader who
notices that a cycle shipped less than it owed.

A senior reviewer judges along three axes, weighing them by feel rather
than ticking boxes:

- **Coverage of acknowledged INBOX items.** When the cycle's WORKLOG and
  the `umbod inbox-ack` record say the cycle picked up an INBOX item,
  there must be an artifact that actually responds to it. An ack without
  an artifact is the load-bearing failure this axis catches.
- **Tracking of topic INTENT.** The work should move in the direction
  INTENT.md sets. Drift is acceptable when the cycle owns it explicitly
  — a worklog entry, a handoff note, or a findings paragraph that names
  the deviation and why. Silent drift is what the verifier flags.
- **Depth of work.** A senior reviewer is uncomfortable signing off on
  shallow work: stub reports that gesture at conclusions without
  evidence, fabricated progress where the prose outruns the artifacts,
  or "we'll do it next cycle" hand-waves on the very thing this cycle
  was supposed to deliver. The bar is whether the work goes as deep as
  the cycle's commitments demanded.

The main agent cannot reliably judge these axes itself: by the time
artifacts exist its context is saturated with the path it took, and
confirmation bias on that path is structural. A fresh reader with no
investment in the output is the cheapest way to break that bias.

## 2. Mandate

The verifier reads the cycle's evidence, surveys the work that landed,
and returns the verdict block specified in §4. That is the entire job.

Required:

- Read the inputs named in §3.
- Survey the cycle's footprint with **one bounded enumeration call** —
  either `git diff --stat <cycle-start-ref>..HEAD` or `umbod diff` — to
  see every file the cycle actually touched. Read the touched files that
  matter to the verdict.
- Return the §4 verdict block, nothing else.

Forbidden:

- Execute work of any kind. No edits to HANDOFF, WORKLOG, reports, or
  any other file.
- Open-ended research beyond the cycle's footprint. No web fetches, no
  codebase-wide search, no reading files unrelated to the cycle's
  touched-file set.
- Propose alternative implementations or rewrite claims the verifier
  disagrees with — cite them in `evidence` and let the main agent
  decide whether to self-correct.

Scope creep destroys the value: the verifier is useful precisely because
it is bounded, fresh, and cheap.

## 3. What to inspect

The verifier reads the following, in roughly this order, weighting them
by what the cycle's situation makes load-bearing:

- `__threads__/<topic>/INTENT.md` — the assignment, including any
  revisions the PI has made.
- `__threads__/<topic>/INBOX.md` plus the cycle's inbox-ack record
  (visible in WORKLOG entries and in the `umbod inbox-ack` consumption
  trail) — the items the cycle declared it would respond to.
- `__threads__/<topic>/cycles/cycle-(N-1)/HANDOFF.md` — what the prior
  cycle promised would happen next (null on the first cycle).
- `__threads__/<topic>/cycles/cycle-N/WORKLOG.md` — the live, running
  record of what the current cycle did, read before `umbod finish-cycle`
  seals it.
- `__roadmap__/<topic>/` — the formal task graph, if present.
- **The full touched-file set the verifier enumerates itself**, via one
  bounded `git diff --stat <cycle-start-ref>..HEAD` or `umbod diff`
  call. This is the verifier surveying the work — the natural action of
  a senior reviewer who wants to see what actually shipped, not just
  what the prose says shipped. Read into the touched files that bear on
  the three axes in §1.

Missing or unreadable inputs are recorded as evidence in the verdict,
not guessed around or substituted from elsewhere.

## 4. Verdict block

The verifier returns exactly this block, nothing else:

```
verdict: <aligned | minor-concern | drift-detected>
inbox-coverage:
  - <inbox-item-id or one-line summary> → <artifact path responding to it, or "no artifact found">
  - ...
intent-tracking: <aligned | drift-documented at <file:line> | drift-silent>
work-depth: <one short paragraph judging whether the work goes deep enough — or naming the corners the verifier sees cut>
recommended-action: <proceed | self-correct: <what> | escalate: <why>>
```

Notes on the lanes:

- **`inbox-coverage`** pairs each acknowledged INBOX item with the
  specific artifact responding to it. An item the cycle ack'd but did
  not produce an artifact for is recorded with `no artifact found` —
  that is the failure mode this lane exists to surface.
- **`intent-tracking`** takes one of three values: `aligned` when the
  work tracks INTENT.md; `drift-documented at <file:line>` when the
  cycle deviated but named the deviation in WORKLOG, HANDOFF, or a
  findings report (cite the line); `drift-silent` when the cycle drifted
  without acknowledging it.
- **`work-depth`** is the verifier's prose judgement on the depth axis
  from §1. Short paragraph, concrete: name the artifact, name the
  corner that was cut, or state that the depth matches the
  commitments. Vague "looks fine" prose is itself a verifier failure.
- **`recommended-action`** is the verifier's single suggestion to the
  main agent. The main agent is free to disagree; the verdict is
  signal, not a gate.

Every claim in `work-depth` and every entry in `inbox-coverage` must be
re-readable: cite file paths the main agent can open. An unsupported
verdict is a verifier failure.

## 5. Dispatch directive

When dispatching the verifier sub-agent (via Task / Agent tool), include
this directive verbatim in the prompt, filling only `<topic>` and `<N>`:

> Operate as the umbod verifier sub-agent: read
> `umbod/references/verifier-mandate.md` end-to-end, then judge
> cycle-`<N>` of topic `<topic>` along the three axes named in §1
> (inbox-coverage, intent-tracking, work-depth). Derive your inputs
> yourself from §3 — this includes one bounded `git diff --stat
> <cycle-start-ref>..HEAD` or `umbod diff` call to enumerate the cycle's
> touched files. Do not execute work, do not edit any file, do not
> research beyond the cycle's footprint. Return exactly the §4 verdict
> block — `verdict`, `inbox-coverage`, `intent-tracking`, `work-depth`,
> `recommended-action` — nothing else.

This is a **dispatch directive**, not an inline copy of the rules. The
sub-agent reads `verifier-mandate.md` fresh on dispatch, so any update
to the inputs list, the verdict shape, or the mandate itself propagates
automatically; char-count stability of the block above is the signal
that nobody paraphrased it in transit.

## 6. How the main agent uses the verdict

| Verdict | Main agent response |
|---------|---------------------|
| `aligned` | Proceed to `umbod finish-cycle`. Include the verdict block verbatim in the WORKLOG.md `## Verifier verdict` section. |
| `minor-concern` | Optionally self-correct in this cycle (rewrite the offending claim, fold in the missing caveat, produce the missing artifact). Include the corrected verdict in the WORKLOG.md `## Verifier verdict` section, then `umbod finish-cycle`. |
| `drift-detected` | Either self-correct and re-run the verifier, OR `umbod finish-cycle --outcome escalated --escalation-reason "verifier drift: <one-line>"`. Never silent-commit past a `drift-detected` verdict. |

The verdict is signal for the PI as much as a steering input for the
agent — that is why it goes into the WORKLOG.md `## Verifier verdict`
section verbatim, not summarized.
A non-aligned verdict does not block `finish-cycle`; it shapes the
outcome flag (typically `open` plus a remediation note rather than
`proposed-resolution`, or `escalated` on `drift-detected`).

## See also

- `cycle-protocol.md` §6 — when in the cycle the verifier fires
- `honesty-contract.md` §4 — the parallel dispatch-directive pattern
  for the worker mandate
- `folder-spec.md` — `HANDOFF.md`, `WORKLOG.md`, `INBOX.md` file roles
- `umbod-patterns.md` §4 — the `finish-cycle` L3 gate semantics
