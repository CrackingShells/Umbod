# Async Setup (working-async bootstrap) — Knowledge Transfer (v0)

Date: 2026-06-18

> **Why this report exists.** This is the *meta* record of how a project gets wired
> for the `working-async` framework, written so the recurring steps can be lifted into
> a dedicated **"async-setup" skill**. It uses usd-bio's `restart` topic + daily routine
> as the worked example, but the value is the generalizable workflow, the decision
> points, the reusable templates, and the gotchas — not the usd-bio specifics.

## Executive Summary

- **What was set up:** the `restart` topic's `INTENT.md` brief (PI-authored, co-drafted
  with the agent) and a daily weekday scheduled routine that drives semi-autonomous
  `working-async` cycles for usd-bio.
- **Primary outcome:** a repeatable 5-step bootstrap shape emerged — *init → author INTENT
  → adapt routine prompt → schedule → pre-flight*. Steps 1, 3, and 4 are near-mechanical
  (skill-automatable); step 2 (authoring INTENT) is the one genuinely creative step that a
  skill should *scaffold and interview for*, not auto-write.
- **Headline gotcha:** the routine prompt was inherited verbatim from a sibling project
  (CRP) and uses CLI surface (`wkas next --explain`, `wkas wake <slug>`) that the installed
  `wkas` does not expose. Prompt/CLI drift is the main thing a skill must guard against.

## The Generalizable Workflow

```
┌─ 1. INIT ──────────┐   wkas init <slug>
│  scaffold topic    │   → __threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md
│  (mechanical)      │   → topic/<slug> branch
└─────────┬──────────┘
          │
┌─ 2. AUTHOR INTENT ─┐   PI-only file. The ONE creative step.
│  decide + write    │   Decisions: mandate scope · scope boundaries ·
│  (interview)       │   deliverables · done-definition · self-containment
└─────────┬──────────┘
          │
┌─ 3. ADAPT PROMPT ──┐   Reuse the coordinator-loop routine prompt;
│  routine template  │   swap project name/path; VERIFY CLI surface matches.
│  (mechanical)      │
└─────────┬──────────┘
          │
┌─ 4. SCHEDULE ──────┐   cron in LOCAL tz (e.g. "0 2 * * 1-5");
│  create routine    │   self-contained prompt (no session memory).
│  (mechanical)      │
└─────────┬──────────┘
          │
┌─ 5. PRE-FLIGHT ────┐   "Run now" once → pre-approve tools + test run;
│  verify + approve  │   confirm wkas on PATH, topic eligible.
└────────────────────┘
```

Steps 1/3/4/5 are checklist-driven; **a skill should automate them and spend its
interaction budget on step 2.**

## Wins

- **`wkas init` removes all structural guesswork.** One command yields the four-file
  topic skeleton (`STATUS`, `INTENT`, `INBOX`, `QUESTIONS`) plus the `topic/<slug>` branch.
  The FSM is enforced by the tool, so the skill never hand-edits these.
- **The INTENT decision framework converged fast.** Two questions did the heavy lifting:
  *(a) mandate scope* (read-only ↔ reconcile ↔ scaffold-next) and *(b) whether to triage an
  external backlog into a proposed topic slicing*. These map to reusable `AskUserQuestion`
  prompts.
- **Self-containment by embedding the backlog into INTENT** made the cycle agent
  independent of external state (the agent has no guaranteed access to macOS Reminders).
  General principle: *any external context the autonomous cycle needs must be pasted into
  INTENT/INBOX, never referenced by location.*
- **Routine prompt is a portable template.** The CRP "coordinator thread + `wkas` loop +
  per-topic report-back" prompt transplanted to usd-bio with only name/path edits.
- **Cron in local timezone** — the scheduler evaluates cron in the user's local tz
  (Asia/Tokyo), so no UTC offset math was needed for "02:00 weekdays" → `0 2 * * 1-5`.

## Pain Points

- **Prompt ↔ CLI drift (highest priority).** The routine prompt calls `wkas next --explain`
  and `wkas wake <topic-slug>`. The installed `wkas` exposes `wkas next` and `wkas wake`
  with **no `--explain` flag and no positional slug** (`wake` auto-picks the next topic and
  emits the manifest). A copied prompt can silently encode commands the target CLI doesn't
  support.
- **Autonomous-run permission trap.** A 02:00 cron run has no human to approve tool prompts
  (`wkas`, git commits, sub-agents, file edits). Without pre-approval the run stalls.
- **App-open dependency.** Scheduled tasks only fire while the desktop app is open; an
  overnight slot silently defers to next launch. Easy to forget when picking a time.
- **Topic-state ambiguity at handoff.** At this session's start `INTENT.md` was an empty
  placeholder *even though* a prior `cycle-000` had already produced a state-of-project
  report and closed (see `__reports__/restart/`). It was unclear whether to re-author or
  resume — a sign the "is this topic fresh or mid-flight?" check wasn't explicit.

## Root Causes

- **Drift:** routine prompts are cloned across projects but the `wkas` binary version is not
  pinned or checked, so prompt assumptions outlive the CLI surface they were written for.
- **Permission trap:** scheduled runs are non-interactive by nature; the framework's default
  is interactive approval. The mismatch is structural, not a one-off.
- **App-open / state-ambiguity:** both stem from no pre-flight checklist — nothing forced a
  look at "will it actually fire?" and "what state is the topic in?" before scheduling.

## Next-Cycle Changes (what the future skill should encode)

- **Instruction changes**
  - Generate the routine prompt from a template whose `wkas` verbs are validated against
    `wkas --help` / `wkas <cmd> --help` at setup time — fail loudly on unknown flags.
  - Prefer machine-readable CLI modes for autonomous runs: `wkas --format json` or the
    `--format llm` mode, rather than parsing human output.
- **Workflow changes**
  - Drive step 2 with a fixed interview: *mandate scope · scope boundaries · deliverables ·
    done-definition · external-context to embed*. Emit a filled INTENT skeleton (below).
  - Add a **pre-flight checklist** as the skill's final gate (see Artifacts).
  - Add a **topic-state probe** (`wkas show <slug>` / `wkas status`) before authoring INTENT,
    so "fresh vs. mid-flight" is decided explicitly.
- **Review-process changes**
  - After scheduling, prompt the user to "Run now" once to (a) pre-approve the toolset and
    (b) serve as the test run — fold both into one action.

## Artifacts to Preserve

**A. INTENT.md skeleton (PI brief)** — frontmatter + the section set that worked:

```markdown
---
topic: <slug>
created: YYYY-MM-DD
---
# Brief
## Purpose            — why this topic exists, in 1 short para
## Deliverable(s)     — concrete outputs; where they live
## Scope boundaries   — explicit in-scope / out-of-scope
## Done definition    — the checklist that ends the topic
## <Embedded context> — paste any external backlog/data the cycle needs verbatim
```

**B. Routine prompt template** (coordinator-loop; `<PROJECT>`/`<PATH>` are the only edits —
**verify the `wkas` verbs against the installed CLI before use**):

```
Daily working session on the <PROJECT> project (<one-line description>).
Work from <PATH>.
1. Invoke the /working-async skill.
2. Loop: while a wake-eligible topic remains that you have not yet worked on this
   session, run one full cycle for it per the skill's protocol (read manifest →
   begin-cycle → work → dispatch verifier sub-agent → finish-cycle with outcome).
   Stop when no eligible topic remains.
3. Report per topic processed: slug, cycle number, verifier verdict, next-decision
   summary. If none was eligible, say so.
You are the coordinator thread; distribute independent units to your team, manage
your own TODOs, and replan them when solid evidence warrants.
```

**C. Schedule parameters used:** taskId `usd-bio-daily-async-cycles`, cron `0 2 * * 1-5`
(local tz = Asia/Tokyo), stored under `~/.claude/scheduled-tasks/`. Self-contained prompt;
`notifyOnCompletion` default on.

**D. Pre-flight checklist** (skill's final gate):
1. `wkas` resolves on PATH in the project dir.
2. Routine prompt's `wkas` verbs/flags exist in `wkas --help`.
3. Target topic is wake-eligible (`wkas next` / `wkas status`).
4. App-open expectation matches the chosen cron slot (warn on overnight).
5. "Run now" executed once → tools pre-approved + test run observed.

**E. Worked example:** usd-bio `restart` INTENT (in `__threads__/restart/INTENT.md`) and
the prior orientation cycle's output (`__reports__/restart/00-state_of_project_v0.md`).

## Open Questions

- **Is `wkas next --explain` (and `wkas wake <slug>`) a planned addition?** The PI flagged
  the CLI-surface caveat to the engineers as "to be fixed eventually." Until it lands, the
  scheduled usd-bio routine encodes verbs the installed `wkas` rejects — should the routine
  prompt be corrected now to the current surface, or left pending the upstream fix?
- **Multi-topic ordering:** when several topics are eligible, what should the routine's loop
  prioritize (priority field? stall counter? PI-defined order?) — the skill needs a default.
- **Workspace-level init:** is there a one-time per-project step (e.g. seeding `__threads__/`
  and the `_errands` default topic) that should precede per-topic `wkas init` in the skill?
