# Setup Interview

> Table of contents (this file exceeds 100 lines)
> - [Overview](#overview)
> - [Question bank (5 inputs)](#question-bank-5-inputs)
> - [Cadence to cron mapping](#cadence-to-cron-mapping)
> - [Self-containment principle](#self-containment-principle)
> - [PI-ownership guardrail](#pi-ownership-guardrail)
> - [Draft-and-confirm flow](#draft-and-confirm-flow)
> - [Fresh-vs-mid-flight probe](#fresh-vs-mid-flight-probe)

## Overview

The setup interview is the only conversation in `umbod-setup`. It
elicits every PI-owned input before any filesystem or CLI operation runs.
The five inputs below must all have explicit PI-confirmed answers before A2
(PI-branch config) proceeds.

**Rule: if any answer is unclear, ask again. Never assign a default for a
PI-owned field.**

## Question bank (5 inputs)

Ask these in order. The table shows what to ask, the default when
the PI is silent, and where the answer is used.

| # | Ask | Default if silent | Feeds |
|---|-----|-------------------|-------|
| 1 | What is your first topic? Provide a kebab-case slug and a one-line purpose. (`_errands` is a low-ceremony catch-all option — offered here, never pre-selected.) | **ask again** | `umbod init <slug>`, INTENT |
| 2 | Describe the INTENT brief: mandate scope, scope boundaries, deliverables, done definition, and any context to embed for autonomous cycles. | **ask again** | INTENT.md |
| 3 | INBOX seed — anything non-durable to tell the first cycle? Ephemeral tasks, reminders, time-sensitive context. | **empty** (no entry; leave INBOX.md empty if silent) | INBOX.md |
| 4 | Cadence and run time in your local timezone (e.g. "every weekday at 09:00 JST"). | **ask again** (see cadence table) | cron schedule |
| 5 | Priority for this topic. | `normal` | STATUS.md |

### Notes on each input

**Input 1 — topic slug.** The slug must be kebab-case and unique under
`__threads__/`. `_errands` is a valid choice for low-ceremony to-do
management; present it explicitly as one option, not as the assumed default.
If the PI names a topic that sounds like a reasonable default without being
asked, confirm that this is their intended slug before calling `umbod init`.

**Input 2 — INTENT brief.** The five sections (Purpose, Deliverables, Scope
boundaries, Done definition, Embedded context) are the structural skeleton.
The PI dictates the content; the LLM may draft from dictation and then the
PI confirms. Do not paraphrase or infer beyond what was explicitly stated.

**Input 3 — INBOX seed.** Default is empty. A seed entry is appropriate only
when the PI has an explicit time-sensitive note for the first cycle. Do not
pre-populate with guesses about what the first cycle should do — that is
INTENT's job.

**Input 4 — cadence.** Cadence is the PI's decision; see the mapping table
below. If the PI says something like "sometimes" or "whenever I feel like
it", present the mapping table and ask the PI to pick a pattern. Do not
assign a cron expression unilaterally.

**Input 5 — priority.** Default is `normal`. Acceptable values: `high`,
`normal`, `low`. This feeds STATUS.md and determines `umbod next` ranking.

## Cadence to cron mapping

Map the PI's natural-language cadence to a cron expression in their local
timezone. `H` is the elicited run-time hour (24h).

| PI says | Cron expression |
|---------|-----------------|
| Every weekday | `0 H * * 1-5` |
| Every other day (Mon/Wed/Fri) | `0 H * * 1,3,5` |
| Twice a week (Mon/Thu) | `0 H * * 1,4` |
| Weekly (Mondays) | `0 H * * 1` |

Use the weekday-based patterns above, not "every N days" — cron cannot
cleanly express arbitrary day intervals, and weekday patterns are both
predictable and calendar-aligned.

If the PI wants a per-topic cadence (daily for hot projects, weekly for
others), the shipped resolution is agent self-gating (A7): a single project
cron; the coordinator loop skips any topic whose last cycle is newer than its
declared cadence. This requires no CLI change.

## Self-containment principle

Autonomous cycles cannot reach external sources (macOS Reminders, calendar
apps, browser tabs, remote APIs). Any context the cycle needs must be pasted
verbatim into INTENT or INBOX at setup time.

Ask the PI: **"Is there any backlog, task list, or document the first cycle
will need? If so, paste its content here now."** Embed the pasted text
verbatim under the Embedded-context section of INTENT.

## PI-ownership guardrail

**This is the assumed-intent hazard killer.** The v0 failure mode was
defaulting topic (`_errands`) and schedule (weekday-daily) without asking.
Both are PI-intent inputs. The guardrail is: the LLM elicits, the PI owns
content; at most the LLM transcribes a PI-dictated draft and the PI confirms.

The LLM's role in this interview is to ask, record, and confirm — not to
author on the PI's behalf. Specific rules:

- `_errands` is offered as one option; it is never pre-selected.
- "Unclear" means ask again; it never means pick a default.
- If the PI's INTENT dictation is ambiguous, read it back and ask for
  confirmation before proceeding.
- The LLM may transcribe a PI-dictated draft verbatim; the PI must confirm
  the transcription before `umbod init` runs.
- Do not infer topic intent from project structure or commit history. Ask.

## Draft-and-confirm flow

For A4 (INTENT authoring), the recommended flow is:

1. The PI dictates the INTENT brief (in any order; the LLM organizes into
   the template sections).
2. The LLM transcribes into `assets/INTENT.template.md` structure and reads
   the result back to the PI.
3. The PI confirms or corrects.
4. Only after PI confirmation does the LLM write `__threads__/<slug>/INTENT.md`.

Do not skip the read-back step. Transcription errors are common; a single
confirmation pass eliminates them before a commit is made.

## Fresh-vs-mid-flight probe

Before authoring INTENT (A4), check whether the topic already has a history.
Run:

```bash
umbod show <slug>
umbod status
```

Interpret the output:

| Situation | Action |
|-----------|--------|
| Topic does not exist | Proceed with `umbod init` (A3), then author INTENT (A4). |
| Topic exists, INTENT is placeholder, no cycle tags | Treat as fresh start: confirm with the PI, then proceed to A4. |
| Topic exists, INTENT is non-empty, closed cycle(s) present | Ask: "This topic has prior cycle history. Do you want to resume from the current INTENT, or start the INTENT fresh?" Do not re-author INTENT without explicit PI instruction. |
| Topic in `needs-pi-review` state | Surface the pending review to the PI before proceeding. Do not run A3–A6 until the PI has acknowledged the review state. |

This probe directly defends the topic-state ambiguity hazard identified in
the usd-bio knowledge-transfer report (a `restart` topic that had a prior
closed cycle with an empty INTENT placeholder — "fresh or mid-flight?" was
never checked).
