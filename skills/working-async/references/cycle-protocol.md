# Cycle Protocol

The per-cycle script the LLM runs on every wake. Six steps, each delegating
all structural concerns to a single `wkas` invocation. For the substrate
schema (STATUS fields, FSM, auto-flip semantics) see `folder-spec.md`. For
the verifier prompt template see `verifier-mandate.md`. For LLM-side use-case
clusters and command incantations (including the per-session agent
identity setup) see `wkas-patterns.md` §0. For the `cycle-NNN`
tag mechanics and the commit authorship model see `git-discipline.md`. For canonical per-command CLI detail
beyond `wkas <cmd> --help`, see `../scripts/wkas/docs/cli.md`.

## Contents

- 1. The principle
- 2. Step 0 — Topic selection
- 3. Step 1 — Wake-up manifest
- 4. Step 2 — Hard-block + begin-cycle
- 5. Step 3 — Decide
- 6. Step 4 — Execute
- 7. Step 5 — Finish-cycle
- 8. Cycle outcomes
- 9. Bounds discipline
- See also

## 1. The principle

The LLM owns *content* (what to read, what to decide, what to write).
`wkas` owns *structure* (which files exist, where, when, with what
metadata). The cycle is a 6-step pipeline; each structural step is exactly
one `wkas` invocation, and the LLM never hand-edits the files `wkas`
manages.

```mermaid
flowchart LR
    S0[wkas wake] --> S1[read manifest]
    S1 --> S2[wkas begin-cycle]
    S2 --> S3[decide]
    S3 --> S4[execute + verify]
    S4 --> S5[wkas finish-cycle]
```

This split is what makes the protocol auditable: every structural state
change corresponds to a single CLI call recorded in the git log. The LLM's
free-form judgement happens *between* CLI calls, never instead of them.

## 2. Step 0 — Topic selection

Run `wkas wake`. The CLI handles enumeration of `__threads__/<topic>/`,
auto-flip evaluation (per `folder-spec.md` §5), and priority ranking.
Returns the chosen topic, the `topic/<slug>` branch name, and the
manifest paths to read in the documented order.
The runtime is responsible for invoking the cycle agent inside a worktree of `topic/<slug>`; `wkas wake` does not change cwd.
The LLM does no filesystem work in this step beyond reading the returned manifest.

| Output field | Meaning |
|--------------|---------|
| `topic` | The chosen topic slug (or `no_eligible_topic`) |
| `branch` | The `topic/<slug>` branch the runtime should check out (if it has not already) |
| `manifest_paths` | Resolved absolute paths for the read order in §3 |
| `auto_flips` | Which `needs-pi-review → active` or `blocked → active` flips fired |

If the output is `no_eligible_topic`, exit cleanly — no `begin-cycle`, no
report. The PI will see the empty wake in their next `wkas status`.

## 3. Step 1 — Wake-up manifest

Read in this exact order. The order is bounded and deterministic so cycles
are replayable; do not skip ahead and do not re-read out of order.

```
Wake-up manifest checklist (copy and tick off as you read):

- [ ] 1. STATUS.md — full
- [ ] 2. INTENT.md — full (revisions are the strongest PI signal)
- [ ] 3. QUESTIONS.md — full
- [ ] 4. INBOX.md — full
- [ ] 5. cycles/cycle-(N-1)/HANDOFF.md — full (null if first cycle)
- [ ] 6. cycles/cycle-(N-1)/WORKLOG.md — for continuity reasoning only
- [ ] 7. Latest report under __reports__/<topic>/, if any
- [ ] 8. Roadmap leaves referenced in last HANDOFF.md — frontmatter only
- [ ] 9. wkas diff output — precise diffs of PI edits since last cycle
```

Items 1–4 are the live PI↔LLM channels. Items 5–6 anchor continuity.
Items 7–8 surface artifacts and decomposition context without pulling
their full bodies into the cycle. Item 9 is the authoritative diff of PI
intent since last cycle — it supersedes any guesswork from mtimes.

## 4. Step 2 — Hard-block + begin-cycle

Run `wkas begin-cycle <topic>`. The CLI first verifies HEAD is on
`topic/<slug>` and refuses otherwise — the runtime-owned-worktree
contract already implied this, but `begin-cycle` now enforces it
explicitly so cycle artifacts can never land on the wrong branch. Then
the CLI auto-checks the hard-block (`folder-spec.md` §6: any open Q
with empty `*answer:*` blocks the cycle). Two paths:

```mermaid
flowchart TD
    BC[wkas begin-cycle] --> HB{open Q?}
    HB -- yes --> FCB[wkas finish-cycle<br/>--outcome blocked-on-questions]
    FCB --> EXIT1[exit cleanly]
    HB -- no --> SNAP[CLI snapshots PI files<br/>refs/wkas/snapshots/&lt;topic&gt;/&lt;NNN&gt;]
    SNAP --> PROCEED[proceed to Step 3]
```

The snapshot at this step is what the next cycle's `wkas wake` will
content-hash against to detect resolution-shaped signals. There is no
manual snapshot management; the CLI handles it.

## 5. Step 3 — Decide

Classify the situation from the manifest. The four cases are not
mutually exclusive — handle each that applies, in this order:

| Situation | Action |
|-----------|--------|
| First cycle (no `cycle-(N-1)`) | Optionally produce an analysis-style report scoping the work; see `writing-reports`. |
| PI revised `INTENT.md` (visible in `wkas diff`) | Integrate the scope change before doing new substantive work. |
| `INBOX.md` has new entries | File each: next-cycle work / new question (promote a PI question via `wkas ask`; soft default — see `wkas-patterns.md` §2) / acknowledged-no-action. Then `wkas inbox-ack --items <sha256>,...` to record consumption (atomic). Ids surfaced in `wake --json` `inbox` array. |
| You identified a steering decision the PI must make | `wkas ask <topic> "..."` (soft default) records it to QUESTIONS.md and the `wkas questions` dashboard without halting the cycle. Use `--hard` only if the cycle truly cannot proceed. **Never bury steering questions in report bodies** — see `honesty-contract.md` §6. |
| Promote-to-Code trigger met | `wkas finish-cycle --outcome escalated --escalation-reason "..."` and exit. |

The decide step produces a one-paragraph plan recorded in `WORKLOG.md`
during execution. It does not produce side effects beyond `wkas ask` and
`wkas inbox-ack`.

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
   not by inlining. `wkas finish-cycle` refuses on untraced tree
   state (see `wkas-patterns.md` §4 for the gate semantics). Read
   `references/honesty-contract.md` on your first cycle if you have
   not.

**Verifier dispatch.** **Dispatch the verifier sub-agent using the
canonical directive in `verifier-mandate.md` §5** — paste it verbatim
into the sub-agent prompt, fill only `<topic>` and `<N>`. The verifier
derives its own input set (including the bounded enumeration of the
cycle's touched files) per the mandate; the orchestrator does not name
artifact paths in the prompt. **Paste the returned verdict block into
`HANDOFF.md` verbatim** — frontmatter on top, the four lanes
(`inbox-coverage`, `intent-tracking`, `work-depth`, `recommended-action`)
land in the body. This step runs before `finish-cycle`. A non-aligned verdict does not block `finish-cycle` — it is
signal for the PI, not a gate — but it should change the outcome
(typically `open` plus a remediation note rather than
`proposed-resolution`, or `escalated` on `drift-detected`).

```mermaid
flowchart LR
    PLAN[orchestrator plans] --> SUB[sub-agents work]
    SUB --> REP[draft report under<br/>__reports__/&lt;topic&gt;/]
    REP --> VER[dispatch verifier]
    VER --> HO[fold verdict into HANDOFF]
```

## 7. Step 5 — Finish-cycle

Run `wkas finish-cycle`. See `wkas-patterns.md` §4 for the runnable
incantation per outcome (`open` / `proposed-resolution` /
`blocked-on-questions` / `escalated`).

The CLI then handles, in one atomic step: drift check (PI files
content-hash vs. snapshot), immutable cycle file writes, STATUS update
per cadence policy, optional roadmap update via `dirtree-rdm`, final
commit, and `cycle/<topic>/NNN` tag (see `git-discipline.md`). The LLM
does not stage, commit, or tag by hand.

`finish-cycle` does not touch worktrees: it leaves the cycle agent's
checkout intact for the runtime to clean up. End-of-topic close
(`wkas close`) merges `topic/<slug>` `--no-ff` into the PI working branch (default `main`; configurable via `wkas.pi.branch`) and ends the
branch's life, but does not remove any worktree either — that is the
runtime's responsibility, since the runtime is what created the
worktree in the first place (see `git-discipline.md` §2).

## 8. Cycle outcomes

| Outcome | When to use | What the CLI does to STATUS |
|---------|-------------|------------------------------|
| `open` | Routine cycle done, more work next time | Per cadence: `per-cycle` → `needs-pi-review`; `on-milestones` → stay `active`. Increments stall counter unless a resolution-shaped signal was seen this cycle. |
| `proposed-resolution` | LLM judges topic complete | `needs-pi-review` + `proposed_resolution: true`. PI confirms via `wkas close`. |
| `blocked-on-questions` | Open Q exists in `QUESTIONS.md` | `state → blocked`. Auto-flips back to `active` when every Q is answered (`folder-spec.md` §5). |
| `escalated` | Promote-to-Code trigger met | `needs-pi-review` + `escalation_reason` populated. PI reads, decides, either reopens or closes. |

The stall counter is per-topic and lives outside `STATUS.md` (see
`folder-spec.md` §5). At `stall_threshold`, `state → stalled` and only
`wkas resume` exits — this is the deferred-decision brake.

## 9. Bounds discipline

A cycle is bounded in two ways:

| Bound | Default | Configurable via |
|-------|---------|------------------|
| Tool calls | ~50 | `wkas` config (per-topic override allowed) |
| Wall time | 30 min | `wkas` config (per-topic override allowed) |

If either bound is exceeded, the LLM exits the cycle with
`outcome: open` plus a `WORKLOG.md` note recording which bound fired and
the partial state of work. The next cycle picks up where this one left
off. Bounded exit is a *feature* — it caps blast radius, keeps cycles
replayable, and prevents one runaway wake from monopolising the topic.

```mermaid
flowchart LR
    EX[execute] --> CHK{bound hit?}
    CHK -- no --> CONT[continue]
    CHK -- yes --> NOTE[WORKLOG note:<br/>bound + partial state]
    NOTE --> FCO[wkas finish-cycle<br/>--outcome open]
```

## See also

- `folder-spec.md` — STATUS schema, FSM, auto-flip semantics, file roles
- `wkas-patterns.md` — LLM-side cookbook with copy-paste incantations for every step
- `honesty-contract.md` — claim-tagging, outcome discipline, escalation triggers, the steering-question anti-pattern
- `verifier-mandate.md` — verifier sub-agent prompt template + verdict format
- `git-discipline.md` — `topic/<slug>` branches, runtime-owned worktrees, `cycle/<topic>/NNN` tags, pre-commit hook
- `../scripts/wkas/docs/cli.md` — canonical PI-facing CLI reference, beyond what `wkas <cmd> --help` covers
