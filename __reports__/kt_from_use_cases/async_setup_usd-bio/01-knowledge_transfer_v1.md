# Async Setup (working-async bootstrap) — Knowledge Transfer (v1)

Date: 2026-06-18
Supersedes: [00-knowledge_transfer_v0.md](00-knowledge_transfer_v0.md) (as-built record; still valid)

> **Why this report exists.** The *meta* record of how a project gets wired for the
> `working-async` framework, written so the recurring steps can be lifted into a dedicated
> **"async-setup" skill**. v1 incorporates a design review with the PI that reframed the
> whole thing around one principle (below) and surfaced a real per-topic-vs-per-project
> cadence fork. usd-bio's `restart` topic + daily routine remain the worked example.

## Executive Summary

- **What was set up:** the `restart` topic's `INTENT.md` brief (PI-authored, agent-drafted)
  and a daily weekday scheduled routine driving semi-autonomous `working-async` cycles.
- **Organizing principle (new in v1):** in this workflow the **LLM is an "enhanced keyboard"
  for the PI**. Every setup step is therefore either an *elicited* PI-intent input or a
  *mechanical* execution. The skill's job is a short **setup interview** (fills the intent
  bucket) followed by a no-further-input mechanical run.
- **v0's blind spots, now corrected:** v0 *assumed* the topic (`_errands` / single topic) and
  *assumed* the schedule (weekday-daily). Both are PI-intent inputs and must be elicited.
- **Headline gotcha (unchanged):** the routine prompt was cloned from a sibling project and
  uses `wkas` verbs the installed CLI doesn't expose. Prompt↔CLI drift is the main hazard.
- **New decision surfaced:** cadence is something the PI wants *per topic*, but the routine is
  *per project* (one cron, loops all eligible topics). Resolving that fork shapes both the
  skill and possibly `wkas` itself.

## The Organizing Principle: elicit vs. execute

```
                 ASYNC-SETUP SKILL
   ┌───────────────────────┬───────────────────────────┐
   │  ELICIT (PI intent)   │   EXECUTE (mechanical)     │
   │  — the setup interview│   — no further input        │
   ├───────────────────────┼───────────────────────────┤
   │ • which topic + slug  │ • wkas init <slug>          │
   │ • INTENT brief        │ • scaffold 4 files + branch │
   │ • INBOX seed (opt.)   │ • generate routine prompt   │
   │   ↳ default EMPTY      │   (from template, CLI-checked)│
   │ • cadence + run time  │ • create scheduled routine  │
   │ • priority            │ • run pre-flight checklist  │
   └───────────────────────┴───────────────────────────┘
```

Rule of thumb: **anything that encodes what the PI wants is elicited; anything that is just
"how working-async is wired" is executed.** When an elicited field is unclear, the skill
*asks* — it never guesses on the PI's behalf.

## The Generalizable Workflow

```
0. SETUP INTERVIEW   (elicit) ── topic? · INTENT? · INBOX seed? · cadence+time? · priority?
        │
1. INIT              wkas init <slug> → __threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md + topic/<slug>
        │
2. WRITE INTENT      PI-only brief, from the interview answers (the one creative step)
        │
3. SEED INBOX        only if the PI gave a seed; else leave empty
        │
4. ADAPT PROMPT      reuse coordinator-loop template; swap name/path; VERIFY wkas verbs vs CLI
        │
5. SCHEDULE          cron in LOCAL tz, from the elicited cadence (see table); self-contained prompt
        │
6. PRE-FLIGHT        "Run now" once → pre-approve tools + test run; confirm wkas on PATH + topic eligible
```

Steps 1, 3–6 are mechanical; step 0 drives everything and step 2 is the creative core.

## Wins

- **`wkas init` removes structural guesswork** — one command yields the four-file topic
  skeleton (`STATUS`, `INTENT`, `INBOX`, `QUESTIONS`) + the `topic/<slug>` branch; the FSM is
  tool-enforced, so the skill never hand-edits these.
- **The INTENT decision interview converged fast** — *mandate scope* (read-only ↔ reconcile ↔
  scaffold-next) and *backlog triage* (yes/no) carried most of the weight.
- **Self-containment principle** — any external context the autonomous cycle needs (e.g. the
  macOS Reminders backlog) is *pasted into* INTENT/INBOX, never referenced by location.
- **Routine prompt is a portable template** — transplanted from the CRP project with only
  name/path edits.
- **Cron in local timezone** — "02:00 weekdays" → `0 2 * * 1-5` with no UTC math.

## Pain Points

- **Prompt ↔ CLI drift (highest priority).** Routine prompt calls `wkas next --explain` and
  `wkas wake <topic-slug>`; installed `wkas` exposes `wkas next` / `wkas wake` with **no
  `--explain` and no positional slug** (`wake` auto-picks + emits the manifest).
- **Autonomous-run permission trap.** A 02:00 cron run has no human to approve tool prompts;
  without pre-approval it stalls.
- **App-open dependency.** Scheduled tasks fire only while the app is open; overnight slots
  silently defer to next launch.
- **Assumed-instead-of-elicited inputs (v0).** Topic and cadence were defaulted, not asked —
  the root motivation for the v1 reframe.
- **Topic-state ambiguity at handoff.** `restart/INTENT.md` was an empty placeholder while a
  prior `cycle-000` had already produced + closed an orientation report — "fresh vs.
  mid-flight?" was never explicitly checked.

## Root Causes

- **Drift:** routine prompts are cloned across projects but the `wkas` version is never checked,
  so prompt assumptions outlive the CLI surface.
- **Permission trap:** scheduled runs are non-interactive by nature; the framework default is
  interactive approval — a structural mismatch.
- **Assumed inputs / app-open / state-ambiguity:** no setup interview and no pre-flight gate
  forced the questions "what does the PI actually want here?" and "will this actually fire?"

## Next-Cycle Changes (what the future skill should encode)

- **Instruction changes**
  - Author the routine prompt from a template whose `wkas` verbs are validated against
    `wkas <cmd> --help` at setup time; fail loudly on unknown flags.
  - Prefer machine-readable CLI for autonomous runs: `wkas --format json` or `--format llm`.
- **Workflow changes**
  - Front the skill with the **setup interview** (topic · INTENT · INBOX seed · cadence+time ·
    priority); treat "unclear" as a prompt to ask, never to default.
  - **INBOX defaults to empty** — seed only on an explicit PI answer; keep it distinct from the
    durable INTENT to avoid duplication.
  - **Topic is always asked**; `_errands` is offered as one "low-ceremony catch-all" option,
    not pre-selected.
  - Add a **topic-state probe** (`wkas show <slug>` / `wkas status`) before authoring INTENT.
  - Add the **pre-flight checklist** (Artifacts) as the final gate, ending in one "Run now".
- **Review-process changes**
  - Fold tool pre-approval and the test run into a single "Run now" action after scheduling.

## Artifacts to Preserve

**A. Setup interview (the elicited inputs)** — the skill's only conversation:

| # | Ask | Default if unclear | Feeds |
|---|---|---|---|
| 1 | First topic + slug + one-line purpose | *ask* (offer `_errands` as catch-all) | `wkas init`, INTENT |
| 2 | INTENT: mandate scope · boundaries · deliverables · done-def · context to embed | *ask* | INTENT.md |
| 3 | INBOX seed — anything non-durable to tell the first cycle? | **empty** | INBOX.md |
| 4 | Cadence + run time (local tz) | *ask* (see table B) | cron |
| 5 | Priority | `normal` | STATUS |

**B. Cadence → cron mapping** (local tz; weekday patterns, not "every N days", which cron
can't express cleanly):

| PI says | Cron |
|---|---|
| Every weekday | `0 H * * 1-5` |
| ~Every other day | `0 H * * 1,3,5` (Mon/Wed/Fri) |
| Twice a week | `0 H * * 1,4` (Mon/Thu) |
| Weekly | `0 H * * 1` (Mondays) |

**C. INTENT.md skeleton** (PI brief):

```markdown
---
topic: <slug>
created: YYYY-MM-DD
---
# Brief
## Purpose            — why this topic exists (1 short para)
## Deliverable(s)     — concrete outputs + where they live
## Scope boundaries   — explicit in-scope / out-of-scope
## Done definition    — the checklist that ends the topic
## <Embedded context> — paste external backlog/data the cycle needs, verbatim
```

**D. Routine prompt template** (`<PROJECT>`/`<PATH>` are the only edits; **verify `wkas` verbs
against the installed CLI first**):

```
Daily working session on the <PROJECT> project (<one-line description>). Work from <PATH>.
1. Invoke the /working-async skill.
2. Loop: while a wake-eligible topic remains that you have not yet worked on this session,
   run one full cycle for it per the skill's protocol (read manifest → begin-cycle → work →
   dispatch verifier sub-agent → finish-cycle with outcome). Stop when none remain.
3. Report per topic: slug, cycle number, verifier verdict, next-decision summary. If none was
   eligible, say so.
You are the coordinator thread; distribute independent units to your team, manage your own
TODOs, and replan them when solid evidence warrants.
```

**E. Schedule parameters used:** taskId `usd-bio-daily-async-cycles`, cron `0 2 * * 1-5`
(local tz = Asia/Tokyo), stored under `~/.claude/scheduled-tasks/`; self-contained prompt.

**F. Pre-flight checklist** (final gate):
1. `wkas` resolves on PATH in the project dir.
2. Routine prompt's `wkas` verbs/flags exist in `wkas --help`.
3. Target topic is wake-eligible (`wkas next` / `wkas status`).
4. App-open expectation matches the chosen cron slot (warn on overnight).
5. "Run now" once → tools pre-approved + test run observed.

**G. Worked example:** `__threads__/restart/INTENT.md` and the prior orientation cycle's
output `__reports__/restart/00-state_of_project_v0.md`.

## Open Questions

- **Per-topic vs. per-project cadence (the v1 fork).** The PI wants cadence to vary by topic
  (daily for hot projects, weekly for others), but the routine is per-project: one cron, and
  `wkas wake` auto-picks across *all* eligible topics with no slug/filter. Three resolutions:
  - **(a) One routine per cadence-class** (a "daily" and a "weekly" routine) — needs
    `wkas wake` to accept a target/filter it currently lacks.
  - **(b) `wkas` gates wake-eligibility by a per-topic cadence** (a "not-eligible-before"
    date) — cleanest long-term; an engineering ask alongside `--explain` / `wake <slug>`.
  - **(c) Agent self-gates** — single daily wake; the loop skips any topic whose last cycle is
    newer than its declared cadence (stored in STATUS/INTENT). Works today, zero CLI change.
  - *Recommendation:* ship **(c)** now to unblock the skill; pursue **(b)** as the durable fix.
- **Is `wkas next --explain` / `wkas wake <slug>` planned?** PI flagged it to engineers as
  "to be fixed eventually." Until it lands, the scheduled usd-bio routine encodes rejected
  verbs — correct the prompt to the current surface now, or wait for the upstream fix?
- **Multi-topic loop ordering.** When several topics are eligible in one wake, what does the
  loop prioritize — priority field? stall counter? PI-defined order? The skill needs a default.
- **Workspace-level init.** Is there a one-time per-project step (seed `__threads__/` and the
  `_errands` default topic) that should precede per-topic `wkas init` in the skill?
