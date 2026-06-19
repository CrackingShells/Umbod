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

- **A0 (Preflight):** binary health check via `wkas doctor`; verb-surface
  validation for the routine prompt.
- **A9 (Run-once pre-approval):** trigger one immediate run after scheduling
  to pre-approve tool prompts and observe a test cycle.

Both are mechanical, fully falsifiable steps — no PI-owned content, no
judgment calls. Run A0 before any other action; run A9 after A8 (schedule).

## A0: doctor procedure

### Step 1 — confirm the binary is on PATH

```bash
which wkas
```

Exit 0: binary found. Proceed.

Non-zero: `wkas` is not on PATH. Build from source:

```bash
cd skills/working-async/scripts/wkas
cargo build --release
export PATH=$PWD/target/release:$PATH
```

Requires a Rust toolchain. If `cargo` is missing, escalate before proceeding.

### Step 2 — run `wkas doctor`

```bash
wkas doctor
```

**Exit 0:** binary is fresh (built from a clean source tree matching the
installed SHA). Proceed to A1.

**Non-zero with a STALE line:** the installed binary is older than the source.
The STALE line names the rebuild command. Example output:

```
CHECK staleness: STALE
  rebuild: cargo install --path /Users/pi/repos/async_work_style/skills/working-async/scripts/wkas
```

Run the named command, then re-run `wkas doctor` until it exits 0.

**Non-zero with an UNKNOWN line:** `wkas doctor` cannot locate the source tree
(e.g. the repo was moved). Re-install from the current source path, then
re-run.

**Non-zero with a WARN line:** the binary was built from a dirty source tree;
provenance is unreliable. Rebuild from a clean tree if provenance matters for
this run.

`wkas doctor` also reports `wkas.pi.branch`, the presence of
`wkas.agent.name`/`wkas.agent.email`, and the current branch versus the PI
branch. Review this output before A1 — it surfaces the PI-branch config state
early.

### A0 post-condition

`wkas doctor` exits 0 before A1 runs. This is falsifiable: run `wkas doctor`;
observe exit code.

## Verb-surface check

Before committing the routine prompt to a schedule (A7), validate every
`wkas` verb the prompt contains against the installed CLI:

```bash
wkas <verb> --help
```

Confirm exit code is 0 for each verb. A non-zero exit means the verb or flag
does not exist on the installed CLI — the prompt must be corrected.

### Why this matters

The usd-bio knowledge-transfer report identified that the cloned routine
prompt contained `wkas wake <topic-slug>` (a positional-slug form that
`wake` does not accept — per cli.md §7, `wkas wake [--dry-run]` takes no
positional argument). The installed CLI rejected the verb; the routine was
effectively broken before the first scheduled run.

A per-verb `--help` check at A7 catches this class of error at setup time,
not at 02:00 on a Tuesday.

### Verbs to check (derive from your prompt)

Read the coordinator-loop template you authored and extract every `wkas`
verb. Validate each:

```bash
wkas wake --help
wkas begin-cycle --help
wkas finish-cycle --help
wkas diff --help
wkas ask --help
wkas inbox-ack --help
```

This list is illustrative; the definitive list is whatever appears in your
prompt. Do not validate verbs the prompt does not use.

## Five-point pre-flight checklist

Run this checklist as the final gate before A9 (run-once pre-approval).

| # | Check | Pass condition |
|---|-------|----------------|
| 1 | `wkas` resolves on PATH in the project directory | `which wkas` exits 0 |
| 2 | `wkas doctor` exits 0 | Binary is fresh; not STALE/WARN/UNKNOWN |
| 3 | Routine prompt verbs exist in installed CLI | All verbs pass `wkas <verb> --help` exit 0 |
| 4 | Target topic is wake-eligible | `wkas next` or `wkas status` shows the topic as active or pi-reviewed |
| 5 | App-open expectation matches the chosen cron slot | Overnight slot → overnight warning delivered to PI (see §Liveness caveat) |

All five must pass before A9. A failure at check 2 → rebuild per doctor
output. A failure at check 3 → correct the prompt and re-validate. A failure
at check 4 → confirm topic state with the PI (may need `wkas ack <slug>`).
