---
name: working-async
description: >
  Drives FSM-governed asynchronous work cycles for any long-running campaign
  (research, writing, code, data analysis) where the agent must hand off state
  cleanly between sessions. The `wkas` CLI is the structural enforcer: every
  cycle transition, status mutation, and handoff artifact is produced through
  it, never by hand. Applies a team-leader methodology in which the main thread
  delegates substantive work to sub-agent threads and dispatches a verifier
  sub-agent before each `finish-cycle` to detect drift from the stated intent.
  Composes with `managing-roadmaps` for leaf-task decomposition, with
  `writing-reports` for stakeholder-reviewable per-cycle reports, and with
  `committing-changes` for commit-message discipline inside cycles.
---

# Working Async

## The One Rule

Drive every structural mutation through `wkas`. Never hand-edit `STATUS.md`,
cycle directories, or perform branch operations directly: the FSM is strict
and silent corruption is the failure mode. If `wkas` does not expose a command
for what you need, escalate — do not improvise.

## Working as a team leader

The main thread is the team leader. Two principles are binding.

**1. Delegate substantive work to sub-agent threads.** The main thread's
context is a scarce shared resource: it must remain a clean integration
surface across the whole cycle. Every substantive unit of work — literature
search, code change, data analysis, paper-writing pass, deep web search —
is dispatched via the runtime's Agent/Task tool to a focused sub-agent. The
sub-agent returns a focused result; the main thread integrates it into the
cycle artifacts. The main thread does not itself perform the deep work.

**2. A verifier sub-agent is required before `wkas finish-cycle`.** Before
finishing any cycle, dispatch a verifier sub-agent. It reads `INTENT.md`, the
latest roadmap state, the prior cycle's `HANDOFF.md`, and the current cycle's
WORKLOG-in-progress, then returns a verdict — `aligned`, `minor concern`, or
`drift detected` — with a one-paragraph rationale. The main thread records
the verdict in `HANDOFF.md`. On `drift detected`: either self-correct and
re-verify, or call `wkas finish-cycle --outcome escalated --escalation-reason
"drift verdict: ..."` and stop.

Why this matters: drift detection is the single highest-leverage check in an
async campaign — small misalignments compound across cycles, and the verifier
is the only mechanism that catches them before they harden into the record.
See `references/verifier-mandate.md` for the full dispatch contract.

## Cycle protocol overview

A cycle runs as: `wkas wake` → read the manifest → `wkas diff` → `wkas
begin-cycle` → execute the work (with sub-agents and the verifier) → `wkas
finish-cycle`. The CLI enforces ordering and rejects out-of-order transitions.
See `references/cycle-protocol.md` for the precise sequence, required inputs
at each step, and the exact artifacts produced.

## Build bootstrap

If `wkas --version` fails, build the CLI from source: `cd
skills/working-async/scripts/wkas && cargo build --release && export
PATH=$PWD/target/release:$PATH`. The user must have a Rust toolchain
available; if `cargo` is missing, escalate before doing anything else.

## Navigation

| When... | Read |
|---|---|
| Setting up a topic / understanding files | `references/folder-spec.md` |
| Running a cycle | `references/cycle-protocol.md` |
| Branching, worktrees, tags | `references/git-discipline.md` |
| Honesty, citations, escalation | `references/honesty-contract.md` |
| Dispatching the verifier sub-agent | `references/verifier-mandate.md` |
| CLI command reference | `references/wkas-cli.md` |

## Composition

Use `managing-roadmaps` whenever a cycle's work needs leaf-task decomposition
into a structured graph; the roadmap then drives intent across cycles. Use
`writing-reports` to produce the per-cycle stakeholder-reviewable report —
the agent picks the report type per outcome (findings, knowledge-transfer,
observation, etc.). `committing-changes` governs commit-message discipline
for any commits made inside a cycle.
