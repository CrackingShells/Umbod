---
name: working-async-setup
description: >
  Bootstraps a project for the working-async framework by running a structured
  setup interview with the PI and then executing the mechanical scaffold steps
  (A0–A10). Distinct from working-async (the cycle-runner skill): this skill
  runs once per project to wire up topics, INTENT briefs, and a scheduled
  routine, then hands control to working-async. Triggers on requests to "set up
  working async in this project", "onboard a project for working-async cycles",
  or "bootstrap the wkas async workflow here". Does not run async cycles.
---

# Working Async Setup

## Purpose

Bootstrap a project so that `working-async` can run autonomous cycles. The
skill interviews the PI (A1, A4, A5 — [PI-OWNED]), executes the mechanical
scaffold (A0/A2/A3/A6), and prepares a validated routine prompt + schedule
(A7/A8/A9), then hands off to `working-async` (A10).

**Not the cycle-runner.** Use `working-async` to run cycles once setup is
complete.

## Action Spine (A0–A10)

Each row is one STRIPS-style action. Mechanical actions carry falsifiable
pre- and post-conditions. PI-OWNED actions are flagged — their structure is
checkable, their content is the PI's and is deliberately non-falsifiable.

| Step | Action | Pre | Post | Detail |
|------|--------|-----|------|--------|
| A0 | **Preflight** | `which wkas` exits 0 | `wkas doctor` exits 0 | [references/preflight.md](references/preflight.md) |
| A1 | **Setup interview** `[PI-OWNED]` | A0 done | Every field has an explicit PI-confirmed answer | [references/setup-interview.md](references/setup-interview.md) |
| A2 | **PI-branch config** | PI branch elicited (A1) | `git config --local wkas.pi.branch` equals the elicited branch | — |
| A3 | **Topic init** | A2 done | `__threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md` exist; `topic/<slug>` branch exists | — |
| A4 | **INTENT authoring** `[PI-OWNED]` | A3 done | Required sections present and non-placeholder | [assets/INTENT.template.md](assets/INTENT.template.md) |
| A5 | **INBOX seed** `[PI-OWNED, conditional]` | A4 done; explicit PI seed answer | INBOX matches the PI's explicit answer (empty if none) | — |
| A6 | **Commit PI files** | A4 (+A5) done | A `pi-ack(<slug>): …` commit exists on the PI branch; topic state is `active` | — |
| A7 | **Routine prompt** | A6 done; A0 verb list | Prompt contains only verbs passing `wkas <verb> --help`; self-contained; self-gating present | [references/routine-prompt.md](references/routine-prompt.md) |
| A8 | **Schedule** | A7 + cadence/time | Scheduled entry exists at the correct cadence/time with the authored prompt | [references/routine-prompt.md](references/routine-prompt.md) §Scheduling |
| A9 | **Run-once pre-approval** | A8 done | One cycle observed to completion; tool prompts pre-approved | [references/preflight.md](references/preflight.md) §Pre-approval |
| A10 | **Handoff** | A9 done | Handoff summary delivered; `working-async` is the active skill | — |

### A2 detail — PI-branch config

```bash
git config --local wkas.pi.branch <branch>
```

Run this **before** `wkas init`. If the PI's integration branch is not
`main`, this is mandatory — every PI command (`wkas ack`, `wkas inbox`,
`wkas pause`, `wkas resume`, etc.) gates on the PI branch and will refuse
from `topic/<slug>` worktrees.

### A3 detail — topic init

```bash
wkas init <slug>
```

Scaffolds `__threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md` and cuts
`topic/<slug>` from the PI branch. Run on the PI working branch after A2.
The slug must be kebab-case; `_errands` is a valid low-ceremony catch-all
(offered by the interview, never pre-selected).

### A6 detail — commit PI files

```bash
wkas ack <slug>
```

Commits the four PI files on the PI working branch. Never raw `git add` +
`git commit` — the CLI verifies FSM preconditions and produces a
`pi-ack(<slug>): …` commit the audit trail can find.

## References

| Reference | When to read |
|-----------|-------------|
| [references/preflight.md](references/preflight.md) | A0 (binary health) and A9 (run-once pre-approval) |
| [references/setup-interview.md](references/setup-interview.md) | A1 (elicitation script, cadence table, guardrails) |
| [references/routine-prompt.md](references/routine-prompt.md) | A7 (template, verb validation) and A8 (scheduling methodology) |
| [assets/INTENT.template.md](assets/INTENT.template.md) | A4 (PI brief skeleton) |
