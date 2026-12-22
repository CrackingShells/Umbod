# Cycle Protocol

The per-cycle script the LLM runs to start and close out a cycle. Six
steps, each delegating all structural concerns to a single `umbod`
invocation. For the substrate schema (STATUS fields, FSM, derived-blocked
semantics) see `folder-spec.md`. For the verifier prompt template see
`verifier-mandate.md`. For LLM-side use-case clusters and command
incantations (including the per-session agent identity setup) see
`umbod-patterns.md` §0. For the `cycle-NNN` tag mechanics and the commit
authorship model see `git-discipline.md`. For canonical per-command CLI
detail beyond `umbod <cmd> --help`, see `../scripts/umbod/docs/cli.md`.

## Contents

- 1. The principle
- 2. Step 0 — Topic selection
- 3. Step 1 — Read the manifest
- 4. Step 2 — begin-cycle
- 5. Step 3 — Decide
- 6. Step 4 — Execute
- 7. Step 5 — Finish-cycle
- 8. Cycle outcomes
- 9. Bounds discipline
- See also

## 1. The principle

The LLM owns *content* (what to read, what to decide, what to write).
`umbod` owns *structure* (which files exist, where, when, with what
metadata). The cycle is a 6-step pipeline; each structural step is exactly
one `umbod` invocation. `WORKLOG.md` is content the LLM hand-authors in
place; every other file `umbod` manages, it never hand-edits.

```mermaid
flowchart LR
    S0[umbod next] --> S1[read manifest + umbod diff]
    S1 --> S2[umbod begin-cycle]
    S2 --> S3[decide]
    S3 --> S4[execute + verify]
    S4 --> S5[umbod finish-cycle]
```

This split is what makes the protocol auditable: every structural state
change corresponds to a single CLI call recorded in the git log. The LLM's
free-form judgement happens *between* CLI calls, never instead of them.

## 2. Step 0 — Topic selection

Run `umbod next --json`. The CLI is a pure, read-only predicate over
`__threads__/<topic>/`: it evaluates the single shared eligibility rule
(`folder-spec.md` §4–5 — state ∈ {`active`, `pi-reviewed`} AND zero open
hard questions) against every topic, ranks the eligible ones by priority
then recency, and returns the winner. There is no STATUS mutation, no
branch checkout, and no auto-flip step — selection no longer performs any
persisted-state transition (`folder-spec.md` §5).

| Output field | Meaning |
|--------------|---------|
| `winner` / `chosen` | The selected topic slug (both fields carry the same value); `null` when no topic is eligible |
| `trace` / `ranking` (only with `--explain`) | Per-candidate state, priority, and `excluded_reason` (`null` when eligible) |

`umbod next` does not print manifest paths, does not change cwd, and does
not check out `topic/<slug>`; `umbod begin-cycle` performs the checkout
and is the command that prints `manifest_paths` (§4). The LLM does no
filesystem work in this step beyond parsing `next`'s output.

If `winner` is `null`, exit cleanly — no `begin-cycle`, no report. The PI
will see the empty cycle in their next `umbod status`.

## 3. Step 1 — Read the manifest

Read in this exact order. The order is bounded and deterministic so cycles
are replayable; do not skip ahead and do not re-read out of order. Items
1–6 live at fixed conventional paths under `__threads__/<slug>/`; `umbod
begin-cycle` (§4) independently prints that same subset back as
`manifest_paths` once it opens the cycle — a record of exactly which files
it snapshotted — but you do not need to wait for that step to read them.

```
Manifest checklist (copy and tick off as you read):

- [ ] 1. STATUS.md — full
- [ ] 2. INTENT.md — full (revisions are the strongest PI signal)
- [ ] 3. QUESTIONS.md — full
- [ ] 4. INBOX.md — full
- [ ] 5. cycles/cycle-(N-1)/HANDOFF.md — full (null if first cycle)
- [ ] 6. cycles/cycle-(N-1)/WORKLOG.md — for continuity reasoning only
- [ ] 7. Latest report under __reports__/<topic>/, if any
- [ ] 8. Roadmap leaves referenced in last HANDOFF.md — frontmatter only
- [ ] 9. umbod diff output — precise diffs of PI edits since last cycle
```

Items 1–4 are the live PI↔LLM channels. Items 5–6 anchor continuity.
Items 7–8 surface artifacts and decomposition context without pulling
their full bodies into the cycle. Item 9 is the one CLI invocation in this
list — run `umbod diff <slug>`, the authoritative diff of PI intent since
last cycle; it supersedes any guesswork from mtimes.

## 4. Step 2 — begin-cycle

Run `umbod begin-cycle <topic>`. The CLI checks out `topic/<slug>` if
HEAD is not already there (refusing only if the tracked working tree is
dirty), so cycle artifacts always land on the right branch; it also syncs
any new PI-branch activity into the topic branch before proceeding.

`begin-cycle` enforces the same eligibility `umbod next` uses
(`folder-spec.md` §4–5). Once the checkout and sync are done and the
command knows it would open a fresh cycle, it re-reads `STATUS.md` and
refuses (`E_REFUSED`, exit 7) unless the state is `active` or `pi-reviewed`
and no hard question is open. Open soft questions never refuse. The
refusal names the state, or the open hard-question ids, and leaves no
cycle directory, no snapshot ref and `STATUS.md` unchanged. Call
`begin-cycle` on the topic `next` selected; the gate is the backstop for a
stale selection (the PI paused the topic, or a finish left it in
`needs-pi-review`, since `next`). `--resume` of an open cycle is exempt: a
cycle the previous session left behind stays continuable even when a hard
question was raised inside it or `STATUS.md` already reads
`needs-pi-review`.

`begin-cycle` also writes `cycles/cycle-NNN/WORKLOG.md` from a template
and commits it immediately — a writable, tracked file the LLM edits
directly across Step 3 and Step 4 as the cycle's running record.

```mermaid
flowchart TD
    N[umbod next] --> BC[umbod begin-cycle &lt;winner&gt;]
    BC --> SNAP[CLI snapshots PI files<br/>refs/umbod/snapshots/&lt;topic&gt;/&lt;NNN&gt;]
    SNAP --> WL[commits cycle-NNN/WORKLOG.md<br/>template, writable]
    WL --> MAN[prints cycle number,<br/>branch, manifest_paths]
    MAN --> PROCEED[proceed to Step 3]
```

If a hard question opens up mid-cycle (Step 4), that is a deliberate LLM
choice via `umbod ask --hard` — the running cycle is not interrupted, and
`--resume` still continues it. The cycle instead ends explicitly via
`umbod finish-cycle --outcome blocked-on-questions` (§7); the next fresh
`begin-cycle` is then refused until the hard question is answered.

The PI-file snapshot taken here is what `umbod diff` walks on the next
cycle to detect resolution-shaped signals. There is no manual snapshot
management; the CLI handles it.

## 5. Step 3 — Decide

Classify the situation from the manifest. The four cases are not
mutually exclusive — handle each that applies, in this order:

| Situation | Action |
|-----------|--------|
| First cycle (no `cycle-(N-1)`) | Optionally produce an analysis-style report scoping the work; see `writing-reports`. |
| PI revised `INTENT.md` (visible in `umbod diff`) | Integrate the scope change before doing new substantive work. |
| `INBOX.md` has new entries | File each: next-cycle work / new question (promote a PI question via `umbod ask`; soft default — see `umbod-patterns.md` §2) / acknowledged-no-action. Then `umbod inbox-ack --items <sha256>,...` to record consumption (atomic). Ids surfaced in `umbod show --json` `inbox` array; pass the `id`, not the `N-` key, so an entry the PI edited after you read it is refused. |
| You identified a steering decision the PI must make | `umbod ask -t <topic> "..."` (soft default) records it to QUESTIONS.md and the `umbod questions` dashboard without halting the cycle. Use `--hard` only if the cycle truly cannot proceed. Realized the question is stale or wrong mid-cycle? `umbod ask -t <topic> --revise -i <Q-NNN> "..."` edits it in place, or `--withdraw -i <Q-NNN>` retracts it (both open-only, agent-side, no branch gate). **Never bury steering questions in report bodies** — see `honesty-contract.md` §6. |
| Promote-to-Code trigger met | `umbod finish-cycle --outcome escalated --escalation-reason "..."` and exit. |

The decide step produces a one-paragraph plan the LLM writes directly
into `cycles/cycle-NNN/WORKLOG.md` — the file `begin-cycle` already
created and committed — as execution gets under way. It does not produce
side effects beyond `umbod ask` and `umbod inbox-ack`.

## 6. Step 4 — Execute

Bounded cycle. Three non-negotiable rules:

1. **Delegate substantive work to sub-agent threads.** The orchestrator
   thread stays small: it dispatches, integrates results, and writes the
   handoff. Sub-agents own implementation, search, and analysis.
2. **Follow instructions in skill `/writing-reports`** to produce at
   least one stakeholder-reviewable report under `__reports__/<topic>/`.
   That skill is the single source of truth for which report types
   exist, when each fits, and what each one owes (frontmatter, sections,
   the model-first / no-code-dump contract). Pick the type from there
   based on the cycle's situation; do not pick from memory or invent a
   shape.
3. **Operate under the honesty contract.** Every artifact you write
   is committed before `finish-cycle` (use the `committing-changes`
   skill; `managing-roadmaps`' 1-step-1-commit handles decomposed
   work automatically). When dispatching sub-agents, include the
   worker mandate directive from `references/honesty-contract.md` §4
   in the prompt — the contract travels with delegation by reference,
   not by inlining. `umbod finish-cycle` refuses on untraced tree
   state (see `umbod-patterns.md` §4 for the gate semantics). Read
   `references/honesty-contract.md` on your first cycle if you have
   not.

**Verifier dispatch.** **Dispatch the verifier sub-agent using the
canonical directive in `verifier-mandate.md` §5** — paste it verbatim
into the sub-agent prompt, fill only `<topic>` and `<N>`. The verifier
derives its own input set (including the bounded enumeration of the
cycle's touched files) per the mandate; the orchestrator does not name
artifact paths in the prompt. **Paste the returned verdict block into
the live (writable) `WORKLOG.md`'s `## Verifier verdict` section,
verbatim.** This step runs before `finish-cycle`. A non-aligned verdict does not block `finish-cycle` — it is
signal for the PI, not a gate — but it should change the outcome
(typically `open` plus a remediation note rather than
`proposed-resolution`, or `escalated` on `drift-detected`).

```mermaid
flowchart LR
    PLAN[orchestrator plans] --> SUB[sub-agents work]
    SUB --> REP[draft report under<br/>__reports__/&lt;topic&gt;/]
    REP --> VER[dispatch verifier]
    VER --> HO[paste verdict into WORKLOG]
```

## 7. Step 5 — Finish-cycle

Run `umbod finish-cycle`. See `umbod-patterns.md` §4 for the runnable
incantation per outcome (`open` / `proposed-resolution` /
`blocked-on-questions` / `escalated`). The command refuses to run if
`cycles/cycle-NNN/WORKLOG.md` was never authored — an untouched template
does not count as a worklog.

The CLI then handles, in one atomic step: sealing the authored
`WORKLOG.md` read-only and content-hashing it, immutable cycle file writes for the rest of
`cycles/cycle-NNN/`, STATUS update per cadence policy, optional roadmap
update via `dirtree-rdm`, final commit, `cycle/<topic>/NNN` tag, and the
`--no-ff` merge-back of `topic/<slug>` into the PI working branch (see
`git-discipline.md`). The LLM does not stage, commit, or tag by hand.

After the merge-back lands, `finish-cycle` checks the PI working branch
back out as its final step — best-effort: a dirty tracked working tree,
or any other checkout failure, only produces one `umbod: warning:` line
naming the branch HEAD was left on, and the command still exits 0, since
the cycle is already complete on the PI working branch by that point. On
the merge-conflict path nothing is realigned: HEAD stays on
`topic/<slug>` exactly where `begin-cycle` left it, until the PI resolves
the conflict on the PI working branch. A later `umbod finish-cycle` on
that cycle finds it already finalized and only completes the missing tag
and the merge-back; it rewrites no cycle file and reports the outcome
recorded in `HANDOFF.md`.
End-of-topic close (`umbod close`) performs no merge and deletes no
branch. Every closed cycle has already propagated to the PI working
branch (default `main`; configurable via `umbod.pi.branch`) through this
same merge-back, so by the time the PI closes a topic there is nothing
left to fold in; `close` only flips the topic to `closed`, and
`topic/<slug>` survives so a closed topic stays `umbod reopen`-able (see
`git-discipline.md` §1 and §2).

## 8. Cycle outcomes

| Outcome | When to use | What the CLI does to STATUS |
|---------|-------------|------------------------------|
| `open` | Routine cycle done, more work next time | Per cadence: `per-cycle` → `needs-pi-review`; `on-milestones` → stay `active`. Increments stall counter unless a resolution-shaped signal was seen this cycle. |
| `proposed-resolution` | LLM judges topic complete | `needs-pi-review` + `proposed_resolution: true`. PI confirms via `umbod close`. |
| `blocked-on-questions` | An open hard question remains after the cycle | `needs-pi-review`, under **either** cadence (this outcome always counts as a milestone). The persisted state is never `blocked` — `Blocked` is dead code that nothing writes any more (`folder-spec.md` §5). The PI must `umbod ack` before the topic is selectable again, and it stays excluded from `umbod next` (derived-blocked, `folder-spec.md` §4) until the hard question is also answered. |
| `escalated` | Promote-to-Code trigger met | `needs-pi-review` + `escalation_reason` populated. PI reads, decides, either reopens or closes. |

The stall counter is per-topic and lives outside `STATUS.md` (see
`folder-spec.md` §5). At `stall_threshold`, `state → stalled` and only
`umbod resume` exits — this is the deferred-decision brake.

## 9. Bounds discipline

A cycle is bounded in two ways:

| Bound | Default | Configurable via |
|-------|---------|------------------|
| Tool calls | ~50 | `umbod` config (per-topic override allowed) |
| Wall time | 30 min | `umbod` config (per-topic override allowed) |

If either bound is exceeded, the LLM writes a note directly into the
live `cycles/cycle-NNN/WORKLOG.md` recording which bound fired and the
partial state of work, then exits the cycle with `outcome: open`. The
next cycle picks up where this one left off. Bounded exit is a *feature*
— it caps blast radius, keeps cycles replayable, and prevents one
runaway cycle from monopolising the topic.

```mermaid
flowchart LR
    EX[execute] --> CHK{bound hit?}
    CHK -- no --> CONT[continue]
    CHK -- yes --> NOTE[write note in<br/>cycle-NNN/WORKLOG.md]
    NOTE --> FCO[umbod finish-cycle<br/>--outcome open]
```

## See also

- `folder-spec.md` — STATUS schema, FSM, derived-blocked semantics, file roles
- `umbod-patterns.md` — LLM-side cookbook with copy-paste incantations for every step
- `honesty-contract.md` — claim-tagging, outcome discipline, escalation triggers, the steering-question anti-pattern
- `verifier-mandate.md` — verifier sub-agent prompt template + verdict format
- `git-discipline.md` — `topic/<slug>` branches, begin-cycle checkout, `cycle/<topic>/NNN` tags, pre-commit hook
- `../scripts/umbod/docs/cli.md` — canonical PI-facing CLI reference, beyond what `umbod <cmd> --help` covers
