---
name: umbod-setup
description: >
  Bootstraps a project for the umbod framework by running a structured
  setup interview with the PI and then executing the mechanical scaffold steps
  (A0–A10). Distinct from umbod (the cycle-runner skill): this skill
  runs once per project to wire up topics, INTENT briefs, and a scheduled
  routine, then hands control to umbod. Triggers on requests to "set up
  working async in this project", "onboard a project for umbod cycles",
  or "bootstrap the umbod workflow here". Does not run async cycles.
---

# Working Async Setup

## Purpose

Bootstrap a project so that `umbod` can run autonomous cycles. The
skill interviews the PI (A1, A4, A5 — [PI-OWNED]), executes the mechanical
scaffold (A0/A2/A3/A6), and prepares a validated routine prompt + schedule
(A7/A8/A9), then hands off to `umbod` (A10).

**Not the cycle-runner.** Use `umbod` to run cycles once setup is
complete.

## Binary missing? Install it

`which umbod` exiting non-zero means the binary is absent. Install it:

```bash
cargo install umbod --locked
```

If `cargo` is missing, stop and escalate to the user. Do not start a cycle.

Then run `umbod doctor` and require exit 0. Compare `umbod --version` with the
`version` in the plugin's `.claude-plugin/plugin.json`. When the binary is
older, run the same install command: it upgrades. Contributors testing a
work-in-progress checkout use the `Building from source (contributors)` section
of the repository README instead.

## Action Spine (A0–A10)

Each row is one STRIPS-style action. Mechanical actions carry falsifiable
pre- and post-conditions. PI-OWNED actions are flagged — their structure is
checkable, their content is the PI's and is deliberately non-falsifiable.

| Step | Action | Pre | Post | Detail |
|------|--------|-----|------|--------|
| A0 | **Preflight** | `which umbod` exits 0 | `umbod doctor` exits 0 | [references/preflight.md](references/preflight.md) |
| A1 | **Setup interview** `[PI-OWNED]` | A0 done | Every field has an explicit PI-confirmed answer | [references/setup-interview.md](references/setup-interview.md) |
| A2 | **PI-branch config** | PI branch elicited (A1) | `git config --local umbod.pi.branch` equals the elicited branch | — |
| A3 | **Topic init** | A2 done | `__threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md` exist; `topic/<slug>` branch exists | — |
| A4 | **INTENT authoring** `[PI-OWNED]` | A3 done | Required sections present and non-placeholder | [assets/INTENT.template.md](assets/INTENT.template.md) |
| A5 | **INBOX seed** `[PI-OWNED, conditional]` | A4 done; explicit PI seed answer | INBOX matches the PI's explicit answer (empty if none) | — |
| A6 | **Commit PI files** | A4 (+A5) done | A `pi-ack(<slug>): …` commit exists on the PI branch; topic state is `active` | — |
| A7 | **Routine prompt** | A6 done; A0 verb list | Prompt contains only verbs passing `umbod <verb> --help`; self-contained; self-gating present | [references/routine-prompt.md](references/routine-prompt.md) |
| A8 | **Schedule** | A7 + cadence/time | Scheduled entry exists at the correct cadence/time with the authored prompt | [references/routine-prompt.md](references/routine-prompt.md) §Scheduling |
| A9 | **Run-once pre-approval** | A8 done | One cycle observed to completion; tool prompts pre-approved | [references/preflight.md](references/preflight.md) §Pre-approval |
| A10 | **Handoff** | A9 done | Handoff summary delivered; `umbod` is the active skill | — |

### A2 detail — PI-branch config

```bash
git config --local umbod.pi.branch <branch>
```

Run this **before** `umbod init`. If the PI's integration branch is not
`main`, this is mandatory — every PI command (`umbod ack`, `umbod inbox`,
`umbod pause`, `umbod resume`, etc.) gates on the PI branch and will refuse
from `topic/<slug>` worktrees.

### A3 detail — topic init

```bash
umbod init <slug>
```

Scaffolds `__threads__/<slug>/{STATUS,INTENT,INBOX,QUESTIONS}.md` and cuts
`topic/<slug>` from the PI branch. Run on the PI working branch after A2.
The slug must be kebab-case; `_errands` is a valid low-ceremony catch-all
(offered by the interview, never pre-selected).

### A6 detail — commit PI files

```bash
umbod ack <slug>
```

Commits the four PI files on the PI working branch. Never raw `git add` +
`git commit` — the CLI verifies FSM preconditions and produces a
`pi-ack(<slug>): …` commit the audit trail can find.

## PI-Ownership Guardrail

**The LLM is an enhanced keyboard and checklist-runner — not the author.**

This skill's job is to elicit PI-owned inputs and execute the mechanical steps.
It must refuse to invent topic choice, INTENT content, INBOX seeds, or cadence.
At most, it may transcribe a PI-dictated draft, then the PI confirms before
anything is written.

### What this means action by action

**A1 — Setup interview `[PI-OWNED]`**
- Structural post-condition: every field has an explicit PI-confirmed answer.
- The skill asks; it never substitutes a "sensible default" for an absent answer.
- `_errands` is offered as a low-ceremony catch-all topic option — it is never
  pre-selected.
- "Unclear" is a prompt to ask again, never to default.

**A4 — INTENT authoring `[PI-OWNED]`**
- Structural post-condition: required sections present and non-placeholder.
- The PI authors the INTENT brief. The LLM may transcribe a PI-dictated draft;
  the PI approves before any commit.
- External context that autonomous cycles need (calendar backlog, Reminders, etc.)
  is pasted verbatim into INTENT/INBOX — autonomous runs cannot reach external
  sources.

**A5 — INBOX seed `[PI-OWNED, conditional]`**
- Structural post-condition: INBOX matches the PI's explicit answer (empty if none).
- If the PI provides no seed, INBOX stays empty. The skill never pre-populates it.

### The binding rule

> **If the PI's intent is unclear on any elicited field, ask again — never
> default, never invent.**

Violating this rule means the LLM has authored content the PI is accountable
for. The three test scenarios that enforce this guardrail are: assumed-intent
probe (empty topic answer → skill asks again), assumed-intent probe (vague
cadence → skill presents the mapping table and asks), and INBOX seed (no PI
answer → INBOX left empty; `umbod ack` commits zero entries).

## References

| Reference | When to read |
|-----------|-------------|
| [references/preflight.md](references/preflight.md) | A0 (binary health) and A9 (run-once pre-approval) |
| [references/setup-interview.md](references/setup-interview.md) | A1 (elicitation script, cadence table, guardrails) |
| [references/routine-prompt.md](references/routine-prompt.md) | A7 (template, verb validation) and A8 (scheduling methodology) |
| [assets/INTENT.template.md](assets/INTENT.template.md) | A4 (PI brief skeleton) |
