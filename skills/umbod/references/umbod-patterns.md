# Umbod Patterns — LLM cookbook

Use-case oriented. This file covers what the LLM agent does inside a cycle:
copy-paste incantations, one cluster per task. For canonical per-command
detail beyond `umbod <cmd> --help` (every flag, every exit code, every PI
verb), see `../scripts/umbod/docs/cli.md`. For ordering rationale see
`cycle-protocol.md`. For why the FSM behaves the way it does see
`folder-spec.md`. For claim-tagging and outcome discipline see
`honesty-contract.md`.

## Contents

- 0. Agent identity setup (declare who you are, each session)
- 1. Starting a cycle
- 2. I have a question for the PI
- 3. I am consuming PI signals (INBOX-ack)
- 4. I am done with the cycle
- 5. I escalated and need to stop
- 6. Discarding an open cycle
- 7. The PI ecosystem (brief awareness map)
- See also

## 0. Agent identity setup (declare who you are, each session)

**Skipping this does not error.** `umbod` records LLM cycle commits
(`begin-cycle`, `finish-cycle`, `inbox-ack`) under the agent identity from
git config, and the agent chain never falls back to `user.*`. So if you
don't set it, commits silently succeed under the neutral synthetic
`umbod <umbod@invalid.local>` identity and mislabel your work — nothing
warns you. That silent success is exactly why this step gets skipped.

The commands live at the top of the `umbod next` block in §1 — run them
there, first thing, as line 1 of every cycle. The rules that make it
reliable:

- **Always set — do not check first, do not skip if already set.**
  `git config` overwrites whatever was there before, so re-asserting your
  identity is self-correcting: a different LLM may have worked this repo in
  a prior session, and skipping the re-assertion leaves *their* identity in
  place on *your* commits.
- **Use `--local`** so the config persists in this repo's `.git/config`
  across the runtime's ephemeral worktrees.
- **Non-Anthropic endpoints** supply their own `umbod.agent.email` (the
  model provider's designated no-reply address).

See `git-discipline.md` §3 and `../scripts/umbod/docs/cli.md`
("Commit authorship") for the full resolution precedence and the
`--author` override flag.

## 1. Starting a cycle

The machine spine of every cycle, top to bottom. `next` returns the
selected topic slug — nothing else; the manifest lives at fixed
conventional paths under that topic's directory. Read them in the order
below, then derive your plan.

```bash
# FIRST, before anything else, every session: declare who you are so cycle
# commits are attributed to you and not the PI (see §0 for why this matters).
# Always run these — do not check first, do not skip if already set.
git config --local umbod.agent.name  "<your own model/agent name>"   # e.g. Claude Opus 4.8
git config --local umbod.agent.email "<your endpoint's no-reply>"    # Claude → noreply@anthropic.com

# Pick a topic. Pure and read-only: no STATUS mutation, no checkout, no
# manifest in the payload.
umbod next --json
# → { "winner": "<slug or null>", "chosen": "<slug or null>" }
# (--explain additionally populates "trace"/"ranking": per-candidate
# state, priority, and excluded_reason — null when eligible)

# If winner is null, exit cleanly — no eligible topic this cycle.

# Read the manifest at __threads__/<slug>/, IN THIS ORDER: STATUS.md,
# INTENT.md, QUESTIONS.md, INBOX.md, then cycles/cycle-(N-1)/{HANDOFF,
# WORKLOG}.md if a prior cycle exists — the order is bounded so cycles
# are replayable. Do not skip ahead, do not re-read out of order.

# Get the precise diff of PI edits since the previous cycle's snapshot.
umbod diff <slug>
# Authoritative diff of PI intent (INTENT, INBOX, QUESTIONS, STATUS).
# Supersedes any guesswork from mtimes.

# Open the cycle directory + take the content snapshot the next cycle
# will diff against. Checks out topic/<slug> if HEAD is not already
# there (refuses only on a dirty tracked tree). Prints the cycle number,
# branch, and manifest_paths — the same per-topic file list above,
# resolved to absolute paths, as a record of exactly what was snapshotted.
umbod begin-cycle <slug>
```

After `begin-cycle`, you own `cycles/cycle-NNN/`. `begin-cycle` creates a
writable `WORKLOG.md` template there — edit it in place as the cycle
proceeds, the same way you'd keep a lab notebook. `umbod finish-cycle`
seals it (read-only + hash + commit) and refuses if it was never
authored; HANDOFF and ARTIFACTS are written by `finish-cycle` itself,
never by hand. Once sealed, all three files are immutable.

## 2. I have a question for the PI

Two shapes to create one, plus two to self-correct one you already
asked. Default soft (cycle keeps going); `--hard` only when the cycle
genuinely cannot proceed without an answer. **Never bury steering questions
in a report body** — the PI's question dashboard goes empty if you do, and
the PI has to hunt the report to find what needs review. See
`honesty-contract.md` §6 for the operational test.

```bash
# Soft default: record a steering question without halting the cycle.
# The topic stays `active`; the question shows in `umbod questions`
# dashboard. Use this when you can keep producing
# useful work meanwhile. -t is optional — omit it and it infers the
# topic from your topic/<slug> HEAD checkout (the mid-cycle default).
umbod ask -t <slug> "Concentration range for the binding assay?"
# → ✓ ask topic <slug>: Q-004 (soft) appended

# Hard: cycle-blocking in effect, though never in STATUS. Records the
# question, and `umbod next` will exclude the topic next time — the
# eligibility predicate derives the exclusion from the count of open
# hard Qs; it never writes a `blocked` state. Pair with --outcome
# blocked-on-questions at end-of-cycle.
umbod ask -t <slug> "Is the disulfide pattern even correct?" --hard
# → ✓ ask topic <slug>: Q-005 (hard) appended
```

The "blocked" exclusion reason is **derived**, not a STATUS field:
`umbod next` and the `show`/`questions` displays recompute it from
`count_open_hard_questions` on every call (`folder-spec.md` §5).
STATUS.md's persisted `state` never becomes `blocked` — nothing in the
current CLI writes that variant — so do not expect to see it there or
write it yourself; the derived overlay is selection- and display-only.

**Self-correction**: realized mid-cycle that a question you asked is
stale, wrong, or moot? Don't hand-edit `QUESTIONS.md` — use the
matching `ask` mode instead. Both are open-only (refused if the target
question is already answered or dismissed) and agent-side — no PI
branch gate, since you're already running these on `topic/<slug>`.

```bash
# Revise: edit the prompt and/or priority of your own open question in
# place. Either TEXT or --priority (or both) must be given — omitting
# both is refused (E_REFUSED: "requested no change"), not a silent
# no-op.
umbod ask -t <slug> --revise -i Q-005 "Revised: does the disulfide pattern match the canonical knot motif?"
# → ✓ revise question Q-005 in topic <slug>: open → open — revised: prompt

# Withdraw: retract your own open question outright. TEXT is an
# optional reason (auto-fills when omitted). Writes the same
# *dismissed:* tombstone the PI's `umbod answer --dismiss` writes, but
# signed `agent` instead of `PI` (folder-spec.md §6).
umbod ask -t <slug> --withdraw -i Q-005
# → ✓ withdraw question Q-005 in topic <slug>: open → dismissed — dismissed by agent: ...
```

The PI's counterpart to withdraw is `umbod answer --dismiss` (§7 below)
— the PI dismisses a question it judges moot, whether open, answered,
or (via `--clear` first) previously dismissed. `--withdraw` here is
scoped to the agent's own still-open questions only.

## 3. I am consuming PI signals (INBOX-ack)

PI INBOX entries carry two handles in `umbod show --json`: a `key`
(`N-003`, the PI's handle for editing; `null` on legacy entries) and an
`id`, the SHA-256 of the entry's text. The human form of `show` prints
`N-003 [ID <7hex>...]` (ASCII `"..."`, never the retired Unicode `…`).
Ack with the full 64-char `id` of each entry you consumed: it is
refused if the PI edited the entry after you read it, so you never
archive text you did not see. A bare key is accepted too, but without
that check — avoid it.

```bash
# Inspect what is in the inbox right now.
umbod show <slug> --json | jq '.inbox'
# → [ { "key": "N-001",
#       "id": "dc6a9a68624dbeca7f879a7a2a78e491317dbb93be07391afe5c2213832a68d0",
#       "preview": "focus on disulfide topology before active-site geometry",
#       "full_text": "N-001\n2026-05-12T09:14:03+00:00\nfocus on disulfide topology before active-site geometry" },
#     ... ]

# Acknowledge the entries you filed. The CLI verifies the digests and
# atomically clears those entries from INBOX.md, archives them under
# cycles/cycle-NNN/INBOX-consumed.md, and records a chore commit.
# `--items` accepts space-separated ids — keep them on one line.
umbod inbox-ack <slug> --items dc6a9a68624dbeca7f879a7a2a78e491317dbb93be07391afe5c2213832a68d0 bb62cad362b3eac5835d2a598d939e4d54f0da97cbb8cb3a5f0f928bf02e810b
```

Ids are the lowercase 64-char SHA-256 hex of the entry's block, trimmed.
`show` and `inbox-ack` read INBOX.md through the same parser, so the ids
you see are the ids the CLI accepts — no transformation needed. Any id
that matches no current entry refuses the whole ack and changes nothing.

## 4. I am done with the cycle

**Commit every file you (or your sub-agents) produced.** Use the
`committing-changes` skill for commit-message discipline as work
proceeds — one commit per logical change, not a single end-of-cycle
dump. `umbod finish-cycle` refuses (`E_REFUSED`, exit 7) on any
uncommitted, non-gitignored file: there is no prefix exemption. This
L3 gate is the last-line-of-defence catch for the honesty contract
(`honesty-contract.md` §5).

`--artifacts` and `--roadmap-refs` play different roles:

- `--artifacts <paths>` — pointer-only. Lists the cycle's report
  artifacts in `ARTIFACTS.md`; the close commit does NOT auto-stage
  them, because the agent committed them already.
- `--roadmap-refs <leaf-paths>` — auto-staged. `dirtree-rdm` mutates
  these files *inside* finish-cycle (after the L3 gate fires), so the
  agent cannot pre-commit those mutations. The close commit stages
  each ref plus every `README.md` from the ref's directory up to
  `__roadmap__/<topic>/`. Refs outside `__roadmap__/<slug>/` are
  recorded in HANDOFF metadata but not staged.

One CLI call writes WORKLOG/HANDOFF/ARTIFACTS, updates STATUS, optionally
updates roadmap nodes via `dirtree-rdm`, commits, and tags
`cycle/<slug>/NNN`. Pick the outcome that matches the cycle's actual
disposition; the outcome must match what the verifier sub-agent saw
(see `verifier-mandate.md`).

```bash
# Routine: more work next time. STATUS → needs-pi-review (per-cycle
# cadence) or stays active (on-milestones cadence).
umbod finish-cycle <slug> \
    --outcome open \
    --next-decision "PI to confirm next-cycle scope or revise INTENT" \
    --artifacts "__reports__/<slug>/03-intermediate_result_v1.md"

# I judge the topic complete. Sets proposed_resolution: true. PI confirms
# by running `umbod close <slug>`. Use sparingly — labelling a cycle
# proposed-resolution while the uncertainty section has substantive
# doubts is a verifier failure.
umbod finish-cycle <slug> \
    --outcome proposed-resolution \
    --next-decision "PI confirm-and-close" \
    --artifacts "__reports__/<slug>/04-knowledge_transfer_v0.md"

# A hard question is open and the cycle cannot proceed. Pair with
# `umbod ask --hard` (see §2). STATUS → needs-pi-review, never `blocked`
# (nothing writes that state). The PI must `umbod ack` before `umbod
# next` selects the topic again, and it stays excluded (derived, see
# folder-spec.md §5) until the hard question is also answered.
umbod finish-cycle <slug> \
    --outcome blocked-on-questions \
    --next-decision "answer Q-005, Q-007 in QUESTIONS.md"

# Promote-to-Code trigger met (see honesty-contract §5). Producing more
# artifacts after this point is a contract violation.
umbod finish-cycle <slug> \
    --outcome escalated \
    --escalation-reason "irreversible: PI must approve before publish"
```

## 5. I escalated and need to stop

After `--outcome escalated`, the agent stops. Don't write a follow-up
report, don't open another sub-agent, don't keep working "while I have you
on the line." The escalation is the signal; producing additional work
dilutes it. See `honesty-contract.md` §5 (triggers) and §6 (anti-pattern).

```bash
# Pattern: escalate the moment the trigger fires, before producing
# progress-shaped output that papers over the unresolved decision.
umbod finish-cycle <slug> \
    --outcome escalated \
    --escalation-reason "tight back-and-forth needed; async cannot support"
# → cycle-NNN closed; STATUS: needs-pi-review with escalation_reason set.
# Stop. The PI sees the escalation in `umbod status` (cycle outcome column).
```

## 6. Discarding an open cycle

If a cycle was opened but its work is unusable (the agent crashed
mid-cycle, the orchestrator timed out, etc.), `abort-cycle` removes the
open cycle directory so the next `begin-cycle` reuses the same slot.

```bash
# Removes only the directory cycles/cycle-NNN/. Refuses (exit 7) when the
# cycle is finalized — a tag, or HANDOFF.md + ARTIFACTS.md committed with a
# `close cycle-NNN` commit — even if the tag is absent in this clone; tags
# are not pushed by default. The refusal states the cycle, close commit
# and tag as facts.
umbod abort-cycle <slug>
# → cycle-NNN discarded (<path>)
```

The hidden snapshot ref at `refs/umbod/snapshots/<slug>/<NNN>` is not
touched by `abort-cycle`; it is what `umbod diff` walks the next cycle.
The next `begin-cycle` takes a fresh snapshot from the current PI files
and proceeds normally.

## 7. The PI ecosystem (brief awareness map)

These exist; the PI invokes them between cycles. **The agent never invokes
any of these** (§1's `umbod next` is the one selection-family command the
agent *does* run itself — it is read-only, so the PI may also run it to
preview the same prediction; it is deliberately not listed below). The
rest are listed here only so the agent recognises the commands when they
appear in commit logs, terminal output, or PI-side documentation. For
canonical detail see `../scripts/umbod/docs/cli.md`.

| Command | Audience | Why it exists |
|---|---|---|
| `umbod init <slug>` | PI | Scaffolds a new topic, cuts `topic/<slug>` from the PI working branch (default `main`; configurable via `umbod.pi.branch`). |
| `umbod pause <slug>` | PI | Parks an active topic so `umbod next` excludes it. |
| `umbod resume <slug>` | PI | Re-enters a `paused` or `stalled` topic. |
| `umbod reopen <slug> --confirm` | PI | Re-enters a `closed` topic; `--confirm` gates accidents. |
| `umbod close <slug>` | PI | Marks done. State change only — the cycle history already reached the PI working branch via `finish-cycle`'s merge-back, and `topic/<slug>` is not deleted. |
| `umbod priority <slug> <high\|normal\|low>` | PI | Adjusts `umbod next`'s ranking. |
| `umbod ack <slug>` | PI | "I reviewed, looks good, continue" — sets `needs-pi-review → pi-reviewed` (selection-eligible like `active`, consumed back to `active` at `begin-cycle`) without forcing a content edit. The only way a `needs-pi-review` topic becomes eligible again. |
| `umbod inbox -t <slug> "..."` | PI | Adds an INBOX entry; `-i N-NNN --add\|--replace\|--remove` edits one. The only write path into INBOX.md. |
| `umbod list` | PI | Cross-project dashboard: health + needs-you per registered project; zoom in with `status`, then `show`. The project name is colored by its most urgent topic state (blocked/stalled, then needs-pi-review, active, pi-reviewed, paused, closed); `--json` rows carry `state` (kebab or `null`). |
| `umbod status` | PI | Per-topic dashboard of one project ("morning-coffee command"); zoom in further with `show <slug>`. |
| `umbod show <slug>` | Shared | Full topic detail (state, last cycle, open Qs, branch, recent commits). The agent reads this during the manifest step (§1); the PI reads it during review. |
| `umbod questions` | Shared | Cross-topic question dashboard, read-only. Bare invocation shows the digest (per-topic open Qs + next_decision). Any of `-t`/`-i`/`--status`/`--show` switches to a filtered flat table; `--full` renders reading cards. |
| `umbod answer -t <t> -i <Q-NNN> "..."` | PI | Writes the answer atomically (auto-signs `— PI, <date>`); `--replace` overwrites, `--add` appends a line below. `--dismiss` writes a tombstone (reason optional, auto-fills); `--clear` removes it (or the answer) again. The PI-facing counterpart to the agent's `umbod ask --revise`/`--withdraw`. |
| `umbod validate` | PI | Read-only sanity check of every topic; exits 1 and lists the violations when any are found. |
| `umbod log <slug> [--cycle N]` | Shared | Render a cycle's WORKLOG/HANDOFF without filesystem nav. |
| `umbod search-reports <query>` | Shared | Scan `__reports__/`. |
| `umbod project [<name>] [--add/--remove/--rename/--reassign] [--confirm]` | PI | CRUD on the cross-project registry (`~/.config/umbod/projects.toml`) so `--project <name>` (see below) can find a project by name instead of a path. Dry-run by default; `--confirm` applies. In list and show mode the name is colored by its most urgent topic state (same precedence as `umbod list`) and `--json` entries carry `state` (kebab or `null`). |
| `umbod discover <path> [--recursive] [--confirm]` | PI | Batch-scans `path` for candidate project roots (dirs with a `__threads__/`) and registers the non-colliding ones in one shot — the fast way to populate the registry `umbod project` manages. |

Two global flags ride alongside every subcommand and are just as much a
PI-side convenience: `--directory <path>` targets an explicit project
root instead of the current directory, and `--project <name>` targets
one by its registered name (overriding `--directory` when both are
given). Neither is consulted by `umbod project`/`umbod discover`
themselves — those two act on the registry, not a project root. See
`../scripts/umbod/docs/cli.md` §2 and §9 for the full contract.

The asymmetry is load-bearing: the PI steers the topic between cycles
through these commands and through editing the four PI files (INTENT,
INBOX, QUESTIONS, STATUS); the agent reads the result at the start of its
next cycle and reacts. The agent never reaches across the boundary.

## See also

- `cycle-protocol.md` — the 6-step ordering discipline these incantations slot into
- `folder-spec.md` — `__threads__/<slug>/` schema, FSM, selection eligibility, role asymmetry
- `honesty-contract.md` — claim-tagging, outcome discipline, escalation triggers, the steering-question anti-pattern
- `verifier-mandate.md` — the verifier sub-agent dispatch contract that runs before every `finish-cycle`
- `git-discipline.md` — branches, runtime worktrees, `cycle/<slug>/NNN` tags, the pre-commit hook
- `../scripts/umbod/docs/cli.md` — canonical per-command CLI documentation (PI-facing; the agent rarely needs this)
