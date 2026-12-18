# Preflight

> Table of contents (this file exceeds 100 lines)
> - [Overview](#overview)
> - [A0: doctor procedure](#a0-doctor-procedure): install check, `doctor` per
>   install source (`registry`, `local`, `unknown`), contributor path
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

Exit 0: binary found. Proceed to step 2.

Non-zero: `umbod` is not on PATH. Install it from crates.io:

```bash
cargo install umbod --locked
```

Requires a Rust toolchain. If `cargo` is missing, escalate before proceeding.
If `cargo` is present and `umbod` is still not found, the cargo bin directory
(`$CARGO_HOME/bin`, default `~/.cargo/bin`) is not on `PATH`; `umbod doctor`
reports this under `Tools`.

**Contributor path.** A contributor testing a work-in-progress checkout builds
it instead of installing the release:

```bash
cargo build --release --manifest-path skills/umbod/scripts/umbod/Cargo.toml
export PATH="$PWD/skills/umbod/scripts/umbod/target/release:$PATH"
```

Everyone else installs from crates.io.

### Step 2 — run `umbod doctor`

```bash
umbod doctor
```

The first section, `Install`, names the install source: `registry`, `local` or
`unknown`. What an exit code means depends on it. In every case, proceed to A1
only on exit 0.

#### `registry` install

Installed with `cargo install umbod --locked`. There is no
source tree, so `Staleness` reads `not applicable`. The exit code is always 0.
`Update` asks the crates.io index for a newer release:

- `current`: nothing to do.
- `available`: a newer release exists, and `Update` prints the command to run,
  `cargo install umbod --locked`. This is advisory; `doctor` still exits 0.
- `unreachable`: the index could not be reached or read (timeout, DNS, TLS,
  a malformed answer). This is a warning, not a failure, and does not mean the
  binary is out of date.
- `skipped`: the lookup did not run because of `--offline` (`-O`) or the
  environment variable `UMBOD_OFFLINE`.

Example, a registry install with a newer release available (the shape taken
from the renderer's tests; the versions and paths are illustrative):

```
▏ Install
▏   source: registry
▏   version: 0.14.0
▏   binary: /home/u/.cargo/bin/umbod

▏ Update
▏   status: available
▏   latest: 0.15.0
▏   command: cargo install umbod --locked

▏ Staleness
▏   status: not applicable
▏   message: installed from crates.io; no source tree to compare

▏ Environment
▏   pi-branch: main
▏   current-branch: main
▏   agent-identity: set

▏ Tools
▏   git: on PATH
▏   cargo-bin: on PATH
```

#### `local` build (contributor path)

Built inside a git checkout: `cargo build`, or
`cargo install --path`. `Update` reads `skipped`, reason `local build`.
`Staleness` compares the commit the binary was built from (`built-from`) with
the HEAD of its `source-dir`:

- `ok`: they match. Exit 0.
- `warn`: they match but the tree was dirty at build time, so provenance is
  unreliable. Exit 0. Rebuild from a clean tree if provenance matters for this
  run.
- `stale`: HEAD has moved on. Exit 7. The `message` line names both ways out:
  rebuild with `cargo install --path <source-dir>`, or move to the release with
  `cargo install umbod --locked`. Run one of them, then re-run `umbod doctor`
  until it exits 0.
- `unknown` (the staleness status, not the install source): the source
  directory or its git repository cannot be found (the checkout was moved or
  deleted). Exit 7. Reinstall with
  `cargo install umbod --locked`, or rebuild from the current checkout.

Example, a stale local build, from running the CLI (home paths shortened). The
exit code is 7, and the same message is also printed to stderr as
`error[E_REFUSED]: ...`:

```
▏ Install
▏   source: local
▏   version: 0.13.0
▏   binary: /home/u/src/Umbod/skills/umbod/scripts/umbod/target/release/umbod
▏   shadowed-by: /home/u/.cargo/bin/umbod

▏ Update
▏   status: skipped
▏   reason: local build

▏ Staleness
▏   status: stale
▏   message: rebuild: cargo install --path /home/u/src/Umbod/skills/umbod/scripts/umbod   (or move to the release: cargo install umbod --locked)
▏   built-from: 3ea0ca6
▏   source-dir: /home/u/src/Umbod/skills/umbod/scripts/umbod
```

#### `unknown` install source

Neither a registry build nor a build inside a git checkout.
It is checked like `local`. When the source cannot be found, the `message`
adds `(or install the release: cargo install umbod --locked)`. Exit 7.

#### `shadowed-by`

Any install source. Another `umbod` sits earlier on `PATH` than
the one you ran. Run `which -a umbod`, and remove or reorder the one you do not
want. This line alone never changes the exit code.

`umbod doctor` also reports the PI branch, whether the agent identity
(`umbod.agent.name`, `umbod.agent.email`) is set, and the current branch
versus the PI branch under `Environment`. Review this output before A1: it
surfaces the PI-branch config state early.

`umbod doctor --offline` (or `UMBOD_OFFLINE=1`) skips the crates.io lookup.
Use it on a machine without network access; it changes nothing else.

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
prompt contained a positional-slug selection form the installed CLI did not
accept. The installed CLI rejected the verb; the routine was effectively
broken before the first scheduled run.

A per-verb `--help` check at A7 catches this class of error at setup time,
not at 02:00 on a Tuesday.

### Verbs to check (derive from your prompt)

Read the coordinator-loop template you authored and extract every `umbod`
verb. Validate each:

```bash
umbod next --help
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
| 2 | `umbod doctor` exits 0 | A `registry` install, or a `local` build that is not `stale` or `unknown`; an update or unreachable warning does not fail it |
| 3 | Routine prompt verbs exist in installed CLI | All verbs pass `umbod <verb> --help` exit 0 |
| 4 | Target topic is next-eligible | `umbod next` or `umbod status` shows the topic as active or pi-reviewed |
| 5 | App-open expectation matches the chosen cron slot | Overnight slot → overnight warning delivered to PI (see §Liveness caveat) |

All five must pass before A9. A failure at check 2 → run a command that
`doctor` names (see A0 step 2). A failure at check 3 → correct the prompt and
re-validate. A failure at check 4 → confirm topic state with the PI (may need `umbod ack <slug>`).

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
2. Observe the full cycle to completion: next → begin-cycle → work →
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
