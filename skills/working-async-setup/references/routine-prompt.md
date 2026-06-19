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

**Key invariant:** every `wkas` verb in the prompt must pass `wkas <verb> --help`
exit 0 against the installed CLI before the prompt is committed to a schedule.

## Coordinator-loop template

The template below is the canonical starting point. `<PROJECT>` and `<PATH>`
are the only edits. Do not change the loop structure or the verb set without
re-validating against the installed CLI (see verb-surface validation below).

```
Daily working session on the <PROJECT> project (<one-line description>).
Work from <PATH>.

1. Invoke the /working-async skill.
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
wkas wake --json       # machine-readable wake manifest
wkas status            # per-topic dashboard if needed
```

When the `wkas` CLI supports `--format json` or `--format llm` on a command,
prefer those flags. This reduces parsing ambiguity in non-interactive runs.

## Verb-surface validation

**Every `wkas` verb and flag the prompt encodes must be validated against the
installed CLI before the prompt is committed to a schedule.** This is the
prompt-to-CLI verb-drift hazard killer.

### Validation procedure (A7)

For each distinct `wkas` verb the prompt contains, run:

```bash
wkas <verb> --help
```

Confirm exit code is 0. A non-zero exit means the verb or flag does not exist
on the installed CLI — the prompt must be corrected before scheduling.

**Example verbs to validate (verify each against your installed CLI):**

```bash
wkas wake --help
wkas begin-cycle --help
wkas finish-cycle --help
wkas diff --help
wkas ask --help
wkas inbox-ack --help
```

Do not hardcode this list. Read the template you authored and validate every
verb that appears in it.

### Known drift cases (from the usd-bio knowledge-transfer report)

The cloned usd-bio routine contained `wkas wake <topic-slug>` (positional
slug). Per cli.md §7, `wkas wake [--dry-run]` accepts no positional argument
— `wake` auto-picks the topic. Any prompt containing `wkas wake <slug>` must
be corrected to `wkas wake` before scheduling.

A prompt containing a verb that fails `--help` is a setup error, not a
runtime error — fix it at A7, not after the first failed cron run.
