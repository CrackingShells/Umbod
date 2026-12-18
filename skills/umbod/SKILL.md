---
name: umbod
description: >
  Drives FSM-governed asynchronous work cycles for any long-running campaign
  (research, writing, code, data analysis) where the agent must hand off state
  cleanly between sessions. The `umbod` CLI is the structural enforcer: every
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

Drive every structural mutation through `umbod`. Never hand-edit `STATUS.md`,
`HANDOFF.md`, `ARTIFACTS.md`, or cycle-directory structure, and never perform
branch operations directly: the FSM is strict and silent corruption is the
failure mode. `WORKLOG.md` is the one exception — author it by hand in place
until `finish-cycle` seals it, after which all three cycle files are
immutable. If `umbod` does not expose a command for what you need, escalate —
do not improvise.

## Working as a team leader

Three binding rules. Each is a one-line signal with a pointer to the file
that carries the rationale and operational test.

**1. Delegate substantive work to sub-agent threads.** The orchestrator
stays small: it dispatches, integrates, and writes the handoff. Sub-agents
own implementation, search, and analysis. See `references/cycle-protocol.md`
§6.

**2. Dispatch the verifier sub-agent before `umbod finish-cycle`.** It
returns `aligned` / `minor-concern` / `drift-detected` plus rationale;
record the verdict verbatim in the WORKLOG.md `## Verifier verdict`
section (before `finish-cycle`). See `references/verifier-mandate.md`.

**3. Surface steering decisions via `umbod ask`.** Soft by default — records
to `QUESTIONS.md` and the `umbod questions` dashboard without
halting the cycle. Use `umbod ask --hard` only when the cycle truly cannot
proceed. **Never bury steering questions in report bodies.** See
`references/honesty-contract.md` §6. If a question you asked turns out
stale or wrong, self-correct with `umbod ask --revise` (edit the prompt/
priority in place) or `umbod ask --withdraw` (retract it) — both
open-only, agent-side, no PI branch gate. The PI's mirror-image verb is
`umbod answer` — including `--dismiss`, its counterpart to
`--withdraw` — for the PI to answer, replace, dismiss, or clear a
question; see `references/umbod-patterns.md` §2 and §7.

## Cycle protocol overview

A cycle runs as: `umbod next` (read-only topic selection) → read the
manifest at the topic's fixed paths → `umbod diff` → `umbod begin-cycle`
(checks out the branch, snapshots the PI files) → execute the work (with
sub-agents and the verifier) → `umbod finish-cycle`. The CLI enforces
ordering and rejects out-of-order transitions. A topic the PI has acked is
in the `pi-reviewed` state: `umbod next` selects it exactly like `active`
— a `needs-pi-review` topic is never auto-reactivated by file edits; the
PI must run `umbod ack` first — and `begin-cycle` consumes `pi-reviewed`
back to `active` once you start incorporating the PI's input. See
`references/cycle-protocol.md` for the precise sequence, required inputs at
each step, and the exact artifacts produced; `references/umbod-patterns.md`
for copy-paste incantations per task.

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

## Multi-project usage — usually not your concern

Every `umbod` invocation defaults to the current directory as the
project root, exactly as before. Two global flags let a caller target a
*different* project without `cd`-ing there first: `--directory <path>`
(an explicit path) or `--project <name>` (a name looked up in the
cross-project registry, `~/.config/umbod/projects.toml`; `--project`
wins if both are given). Listing project health (`umbod list`),
registering, renaming, or discovering projects (`umbod project`,
`umbod discover`) is a **PI-side, between-cycles** concern — like the
rest of `references/umbod-patterns.md` §7's awareness map, the agent
recognizes these commands but never runs them.
Within a single cycle you are already inside the right project's
checkout, so neither flag is something you reach for. Full reference:
`scripts/umbod/docs/cli.md` §2 and §9.

## Identity bootstrap — declare who you are

Your cycle commits (`begin-cycle`, `finish-cycle`, `inbox-ack`, and the
cycle-boundary merges) are attributed to **you**, the LLM agent — not the
PI. So the research trace can tell your work apart from the human's,
declare your identity **at the start of each session**, before any cycle
work:

```bash
git config --local umbod.agent.name  "<your own model/agent name>"          # e.g. Claude Opus 4.8
git config --local umbod.agent.email "<your endpoint's no-reply address>"   # Claude → noreply@anthropic.com
```

Run these **every time you start, always to your own identity — not only
when unset** (a prior model's identity persists otherwise). Skipping does
not error: commits silently land under a neutral `umbod` identity and
mislabel your work. The commands also lead the `umbod next` block, so they
run as line 1 of every cycle. Full rationale: `references/umbod-patterns.md`
§0; resolution precedence and the `--author` override:
`scripts/umbod/docs/cli.md` ("Commit authorship").

If the repo's PI integration branch is not `main`, set `umbod.pi.branch`
once: `git config --local umbod.pi.branch dev`. This governs the PI HEAD
gate on every PI command, `umbod init`, and the cycle-boundary merges.
Default is `main`; see `scripts/umbod/docs/cli.md` ("PI working branch").

## Navigation

References are organised by *when to read*. Operational refs are read on
every cycle; conceptual refs are read on the first cycle and cached
thereafter; the PI-facing reference is rarely needed because
`umbod <cmd> --help` covers the vast majority of detail-level questions
the agent might have.

| When to read | File |
|---|---|
| Every cycle (operational — copy-paste incantations) | `references/umbod-patterns.md` |
| Every cycle (operational — ordering discipline) | `references/cycle-protocol.md` |
| First cycle, then cached (conceptual — files, FSM, role asymmetry) | `references/folder-spec.md` |
| First cycle, then cached (conceptual — claim-tagging, outcomes, escalation) | `references/honesty-contract.md` |
| Before dispatching the verifier sub-agent | `references/verifier-mandate.md` |
| When branching, worktrees, or tags get non-obvious | `references/git-discipline.md` |
| Rarely — only when `umbod <cmd> --help` is insufficient (PI-facing) | `scripts/umbod/docs/cli.md` |

## Composition

Use `managing-roadmaps` whenever a cycle's work needs leaf-task decomposition
into a structured graph; the roadmap then drives intent across cycles. Use
`writing-reports` to produce the per-cycle stakeholder-reviewable report —
the agent picks the report type per outcome (findings, knowledge-transfer,
observation, etc.). `committing-changes` governs commit-message discipline
for any commits made inside a cycle.
