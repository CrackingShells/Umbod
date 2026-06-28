# Routine Prompt

> Table of contents (this file exceeds 100 lines)
> - [Overview](#overview)
> - [Coordinator-loop template](#coordinator-loop-template)
> - [Verb-surface validation](#verb-surface-validation)
> - [Cadence self-gating](#cadence-self-gating)
> - [Scheduling methodology](#scheduling-methodology)
> - [Liveness caveat](#liveness-caveat)

## Overview

This reference covers A7 (routine prompt) and A8 (schedule). A7 produces a
self-contained coordinator-loop prompt; A8 translates the PI's cadence into a
schedule using the runtime's own scheduling facility.

**Key invariant:** every `umbod` verb in the prompt must pass `umbod <verb> --help`
exit 0 against the installed CLI before the prompt is committed to a schedule.

## Coordinator-loop template

The template below is the canonical starting point. `<PROJECT>` and `<PATH>`
are the only edits. Do not change the loop structure or the verb set without
re-validating against the installed CLI (see verb-surface validation below).

```
Daily working session on the <PROJECT> project (<one-line description>).
Work from <PATH>.

1. Invoke the /umbod skill.
2. Loop: while a wake-eligible topic remains that you have not yet worked on
   this session, run one full cycle for it per the skill's protocol
   (read manifest → begin-cycle → work → dispatch verifier sub-agent →
   finish-cycle with outcome). Stop when none remain.
3. Report per topic: slug, cycle number, verifier verdict, next-decision
   summary. If none was eligible, say so.

You are the coordinator thread; distribute independent units to your team,
manage your own TODOs, and replan them when solid evidence warrants.
```

### Adaptation checklist

Before scheduling, adapt the template:

1. Replace `<PROJECT>` with the project name (e.g. `usd-bio`).
2. Replace `<PATH>` with the project's absolute path (e.g. `/Users/pi/usd-bio`).
3. Replace the parenthetical description with a one-line project summary.
4. Add the cadence self-gating instruction (see §Cadence self-gating).
5. Validate all verbs (see §Verb-surface validation).

### Machine-readable output preference

Autonomous runs benefit from structured output. In the loop body, prefer:

```bash
umbod wake --json       # machine-readable wake manifest
umbod status            # per-topic dashboard if needed
```

When the `umbod` CLI supports `--format json` or `--format llm` on a command,
prefer those flags. This reduces parsing ambiguity in non-interactive runs.

## Verb-surface validation

**Every `umbod` verb and flag the prompt encodes must be validated against the
installed CLI before the prompt is committed to a schedule.** This is the
prompt-to-CLI verb-drift hazard killer.

### Validation procedure (A7)

For each distinct `umbod` verb the prompt contains, run:

```bash
umbod <verb> --help
```

Confirm exit code is 0. A non-zero exit means the verb or flag does not exist
on the installed CLI — the prompt must be corrected before scheduling.

**Example verbs to validate (verify each against your installed CLI):**

```bash
umbod wake --help
umbod begin-cycle --help
umbod finish-cycle --help
umbod diff --help
umbod ask --help
umbod inbox-ack --help
```

Do not hardcode this list. Read the template you authored and validate every
verb that appears in it.

### Known drift cases (from the usd-bio knowledge-transfer report)

The cloned usd-bio routine contained `umbod wake <topic-slug>` (positional
slug). Per cli.md §7, `umbod wake [--dry-run]` accepts no positional argument
— `wake` auto-picks the topic. Any prompt containing `umbod wake <slug>` must
be corrected to `umbod wake` before scheduling.

A prompt containing a verb that fails `--help` is a setup error, not a
runtime error — fix it at A7, not after the first failed cron run.

## Cadence self-gating

The shipped resolution for per-topic cadence (from the KT open-question (c)):

> **One schedule per project. The coordinator loop self-gates per topic.**

The coordinator loop skips any topic whose last cycle is newer than its
declared cadence. This rides on a single project-level cron with zero CLI
change — no per-topic schedules, no `umbod` engineering work.

### How to encode self-gating in the prompt

Add a self-gating instruction to the loop body. Example phrasing:

```
For each wake-eligible topic:
  - Check the topic's declared cadence (stored in STATUS.md or INTENT.md).
  - Check the last cycle's close timestamp (from HANDOFF.md or git tag).
  - If the elapsed time since the last cycle is less than the declared cadence,
    skip this topic for this session and note it in the report.
  - Otherwise, run one full cycle.
```

The cadence value is the PI's answer from interview input 4. The LLM reads it
from the topic files at wake time and applies the gating logic itself — no
CLI flag, no external state.

## Scheduling methodology

A8 translates the cadence + run time into a scheduled entry using whatever
scheduling facility the runtime provides. The methodology is the same
regardless of which tool creates the schedule:

1. **Express cadence as a cron expression in local timezone.** Use the
   cadence-to-cron table in `references/setup-interview.md`. Substitute `H`
   with the PI's confirmed run-time hour (24h format).
   Example: "every weekday at 09:00 JST" → `0 9 * * 1-5` (Asia/Tokyo).

2. **The prompt must be self-contained.** Paste the full coordinator-loop
   prompt (with `<PROJECT>` and `<PATH>` substituted) into the schedule
   entry. Do not reference an external file — autonomous runs cannot resolve
   relative paths or open editors.

3. **Include the project path explicitly.** The runtime may not inherit the
   shell's working directory; an absolute path eliminates ambiguity.

4. **Use the runtime's native scheduling facility.** Do not hardcode the
   names of specific scheduling MCP tools in this skill or in the routine
   prompt. Instruct the agent: "Use whatever scheduling facility this runtime
   provides." The mechanism is runtime-specific; the methodology is universal.

5. **Warn on overnight slots.** If the PI's chosen run time is outside
   business hours (e.g. 02:00), surface the liveness caveat before
   scheduling (see §Liveness caveat).

## Liveness caveat

Scheduled tasks fire only while the runtime and application are live. An
overnight slot (e.g. 02:00) silently defers to the next launch if the app is
not running at that time.

**When the PI chooses an overnight cron slot, warn explicitly:**

> "The chosen run time (02:00) is outside typical operating hours. Scheduled
> tasks fire only while the app is open. If the app is closed at 02:00, the
> task will defer to the next launch. Consider a daytime slot (e.g. 09:00)
> if consistent execution is required."

This warning is observable output of A8 and is asserted in the schedule
scenario test (SP-1 in the test-definition report).
