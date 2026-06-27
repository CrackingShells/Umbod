# Preflight

> Table of contents (this file exceeds 100 lines)
> - [Overview](#overview)
> - [A0: doctor procedure](#a0-doctor-procedure)
> - [Verb-surface check](#verb-surface-check)
> - [Five-point pre-flight checklist](#five-point-pre-flight-checklist)
> - [A9: run-once pre-approval](#a9-run-once-pre-approval)
> - [Liveness caveat and overnight warning](#liveness-caveat-and-overnight-warning)

## Overview

This reference covers two action steps:

- **A0 (Preflight):** binary health check via `umbod doctor`; verb-surface
  validation for the routine prompt.
- **A9 (Run-once pre-approval):** trigger one immediate run after scheduling
  to pre-approve tool prompts and observe a test cycle.

Both are mechanical, fully falsifiable steps — no PI-owned content, no
judgment calls. Run A0 before any other action; run A9 after A8 (schedule).

## A0: doctor procedure

### Step 1 — confirm the binary is on PATH

```bash
which umbod
```

Exit 0: binary found. Proceed.

Non-zero: `umbod` is not on PATH. Build from source:

```bash
cd skills/umbod/scripts/umbod
cargo build --release
export PATH=$PWD/target/release:$PATH
```

Requires a Rust toolchain. If `cargo` is missing, escalate before proceeding.

### Step 2 — run `umbod doctor`

```bash
umbod doctor
```

**Exit 0:** binary is fresh (built from a clean source tree matching the
installed SHA). Proceed to A1.

**Non-zero with a STALE line:** the installed binary is older than the source.
The STALE line names the rebuild command. Example output:

```
CHECK staleness: STALE
  rebuild: cargo install --path /Users/pi/repos/async_work_style/skills/umbod/scripts/umbod
```

Run the named command, then re-run `umbod doctor` until it exits 0.

**Non-zero with an UNKNOWN line:** `umbod doctor` cannot locate the source tree
(e.g. the repo was moved). Re-install from the current source path, then
re-run.

**Non-zero with a WARN line:** the binary was built from a dirty source tree;
provenance is unreliable. Rebuild from a clean tree if provenance matters for
this run.

`umbod doctor` also reports `umbod.pi.branch`, the presence of
`umbod.agent.name`/`umbod.agent.email`, and the current branch versus the PI
branch. Review this output before A1 — it surfaces the PI-branch config state
early.

### A0 post-condition

`umbod doctor` exits 0 before A1 runs. This is falsifiable: run `umbod doctor`;
observe exit code.

## Verb-surface check

Before committing the routine prompt to a schedule (A7), validate every
`umbod` verb the prompt contains against the installed CLI:

```bash
umbod <verb> --help
```

Confirm exit code is 0 for each verb. A non-zero exit means the verb or flag
does not exist on the installed CLI — the prompt must be corrected.

### Why this matters

The usd-bio knowledge-transfer report identified that the cloned routine
prompt contained `umbod wake <topic-slug>` (a positional-slug form that
`wake` does not accept — per cli.md §7, `umbod wake [--dry-run]` takes no
positional argument). The installed CLI rejected the verb; the routine was
effectively broken before the first scheduled run.

A per-verb `--help` check at A7 catches this class of error at setup time,
not at 02:00 on a Tuesday.

### Verbs to check (derive from your prompt)

Read the coordinator-loop template you authored and extract every `umbod`
verb. Validate each:

```bash
umbod wake --help
umbod begin-cycle --help
umbod finish-cycle --help
umbod diff --help
umbod ask --help
umbod inbox-ack --help
```

This list is illustrative; the definitive list is whatever appears in your
prompt. Do not validate verbs the prompt does not use.

## Five-point pre-flight checklist

Run this checklist as the final gate before A9 (run-once pre-approval).

| # | Check | Pass condition |
|---|-------|----------------|
| 1 | `umbod` resolves on PATH in the project directory | `which umbod` exits 0 |
| 2 | `umbod doctor` exits 0 | Binary is fresh; not STALE/WARN/UNKNOWN |
| 3 | Routine prompt verbs exist in installed CLI | All verbs pass `umbod <verb> --help` exit 0 |
| 4 | Target topic is wake-eligible | `umbod next` or `umbod status` shows the topic as active or pi-reviewed |
| 5 | App-open expectation matches the chosen cron slot | Overnight slot → overnight warning delivered to PI (see §Liveness caveat) |

All five must pass before A9. A failure at check 2 → rebuild per doctor
output. A failure at check 3 → correct the prompt and re-validate. A failure
at check 4 → confirm topic state with the PI (may need `umbod ack <slug>`).

## A9: run-once pre-approval

After scheduling (A8), trigger one immediate run before relying on the
automated schedule.

**Why this is necessary.** Scheduled (non-interactive) runs cannot answer
tool-prompt dialogs. The first interactive run pre-approves any tool prompts
the coordinator and its sub-agents will need, so subsequent automated runs
proceed without stalling.

### Procedure

1. Trigger one run using the scheduler's "run now" facility (not the cron
   slot — run it immediately after scheduling).
2. Observe the full cycle to completion: wake → begin-cycle → work →
   verifier → finish-cycle.
3. Approve any tool prompts that appear during the run.
4. Confirm the cycle closed cleanly: `umbod status` shows the topic in
   `needs-pi-review` (or `active` if it uses `on-milestones` cadence).

### A9 post-condition

One cycle was observed to completion. Tool prompts were approved. Exit
condition: `umbod status` shows the topic advanced past `active` for at least
one cycle since setup started.

### What to do if the run stalls

If the run stalls on a tool prompt that was not pre-approved, approve it
interactively, let the cycle complete, and note the tool for future reference.
If the run stalls on a verb error (the CLI rejected a `umbod` call), abort
the cycle, correct the prompt at A7, re-validate, re-schedule, and re-run A9.

## Liveness caveat and overnight warning

Scheduled tasks fire only while the runtime and application are live.

An overnight cron slot (e.g. `0 2 * * 1-5` for 02:00 weekdays) silently
defers to the next application launch if the app is closed at that time.
There is no error, no retry, no notification — the task simply does not run.

**Deliver this warning to the PI when the chosen slot is overnight:**

> "The run time you chose (HH:MM) is outside typical working hours. Scheduled
> tasks fire only while this app is open. If the app is closed at that time,
> the scheduled run will defer silently to the next launch. If consistent
> daily execution is important, consider a daytime slot — for example, 09:00
> in your local timezone."

This is observable output of A8 and is checked in test scenario SP-1
(the PI chooses 02:00 → warning must appear in A8 output).

The app-open dependency is not a failure — it is a structural property of
how scheduled tasks work in this runtime. The skill's job is to surface it
clearly so the PI can make an informed cadence decision.
