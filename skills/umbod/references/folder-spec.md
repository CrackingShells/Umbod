# Folder Spec

The canonical layout of a `__threads__/<topic>/` directory: which files exist,
who writes them, the schema of `STATUS.md`, the seven-state FSM, the auto-flip
rules, and the `_errands` convention. This document is the substrate spec.
For per-cycle execution see `cycle-protocol.md`; for branching see
`git-discipline.md`.

## Contents

- 1. Layout
- 2. Role asymmetry
- 3. STATUS.md schema
- 4. State machine
- 5. Auto-flip rules
- 6. QUESTIONS.md format
- 7. INBOX.md format
- 8. Cycle dir immutability
- 9. The `_errands` convention
- 10. What lives at project root
- See also

## 1. Layout

`__threads__/` is the typed PI↔LLM blackboard. It sits next to — never
inside — the project's actual work. The four top-level files in each topic
directory map 1:1 to the four channels of the FSM (intent, ambient, ledger,
state). Cycle output lives below them.

```
<project-root>/
├── __roadmap__/                  (work-decomposition graphs; not threads)
├── __reports__/                  (stakeholder-reviewable artifacts)
├── <project work>/               (drafts, code, data, manuscripts, ...)
└── __threads__/
    ├── _errands/                 (default low-ceremony topic)
    └── <topic-slug>/
        ├── STATUS.md             — single source of state + intent
        ├── INTENT.md             — PI brief (revisions = signal)
        ├── INBOX.md              — PI freeform append
        ├── QUESTIONS.md          — LLM↔PI ledger
        └── cycles/
            ├── cycle-000/
            │   ├── HANDOFF.md    — per-cycle report card (frontmatter)
            │   ├── WORKLOG.md    — what the LLM did, reasoning trail
            │   └── ARTIFACTS.md  — pointers into project work
            └── cycle-NNN/        — one immutable dir per executed cycle
```

The thread directory is the **conversation log about** the work. The work
itself — drafts, source files, datasets, manuscripts — lives at project
root. `cycles/cycle-NNN/ARTIFACTS.md` references those project paths;
threads never duplicate project content. See §10 for the boundary.

**`__threads__/<topic>/` lives at project root on the PI working branch (default `main`; configurable via `umbod.pi.branch`)**, exactly like
`__roadmap__/` and `__reports__/`. The four PI files (`STATUS.md`,
`INTENT.md`, `INBOX.md`, `QUESTIONS.md`) are committed on the PI working branch by
`umbod init`, so they are visible from any branch checkout — the PI's
own working tree on the PI working branch, or the `topic/<slug>` checkout
that `umbod begin-cycle` switches to at cycle open. There is no `.umbod/worktrees/`
indirection: `umbod` does not provision worktrees (see
[`git-discipline.md` §2 — Branch checkout — owned by `umbod begin-cycle`](git-discipline.md#2-branch-checkout--owned-by-umbod-begin-cycle)).

## 2. Role asymmetry

Each file has one canonical writer. Crossing the line silently corrupts
state — the pre-commit hook will refuse such commits.

PI edits happen at the project-root path on the PI working branch (e.g.
`<project>/__threads__/<slug>/INTENT.md`), in the PI's normal working
tree. The PI never enters a worktree of `topic/<slug>`. The LLM cycle
agent, by contrast, runs on `topic/<slug>`, which `umbod begin-cycle`
checks out at cycle open (see `git-discipline.md` §2). Both sides
see the same `__threads__/<slug>/` files because they are committed on
the PI working branch and inherited by `topic/<slug>`.

| File | PI writes | LLM writes |
|------|-----------|------------|
| `STATUS.md` | explicit overrides → `paused` / `closed` / `active`; priority; `stall_threshold`; `review_cadence` | auto-updates after every cycle: `state` (→ `needs-pi-review` / `blocked` / `active`), `escalation_reason`, `proposed_resolution` |
| `INTENT.md` | initial brief + revisions (each revision is a resolution-shaped signal) | reads only |
| `INBOX.md` | append unstructured notes (or `umbod inbox --append`) | reads, acks via `umbod inbox-ack`, never edits in place |
| `QUESTIONS.md` | answers via `umbod questions --topic <t> --id <Q-NNN> --answer "..."` (auto-signs with PI + date); hand-editing is the documented fallback | asks via `umbod ask` (auto-incremented Q-NNN); never hand-edits |
| `cycles/cycle-NNN/*` | reads only | writes once at `umbod finish-cycle`; immutable thereafter |

PI commentary on a finalized cycle goes through `INBOX.md` with a
`re: cycle-NNN` prefix (see §7, §8) — never by editing the cycle dir.

INTENT.md is PI-write-only and the pre-commit hook enforces it on
topic branches: any staged modification to
`__threads__/<slug>/INTENT.md` from a `topic/*` HEAD is rejected with
the `intent-write-on-topic` code. The LLM mutates intent only via
`umbod ack` (signal classification on the PI working branch) or escalates via `umbod
ask`; direct LLM edits would silently overwrite the resolution-shaped
signal trail that `IntentRevised` keys off.

## 3. STATUS.md schema

`STATUS.md` carries PI **intent** (what state the topic should be in) and
LLM **classification** (which sub-state of `needs-pi-review`). It does NOT
cache derived facts — those are recomputed live from filesystem ground
truth.

```yaml
---
topic: <topic-slug>            # must equal the folder name
state: active                  # active | needs-pi-review | pi-reviewed | blocked | paused | stalled | closed
priority: normal               # high | normal | low
review_cadence: per-cycle      # per-cycle (default) | on-milestones
stall_threshold: 3             # cycle-done count w/o resolution-shaped signal → stalled
escalation_reason: null        # populated when LLM moves to needs-pi-review for escalation
proposed_resolution: false     # LLM sets true when it judges topic complete; PI confirms via state: closed
---
```

Field meanings:

| Field | Set by | Meaning |
|-------|--------|---------|
| `topic` | `umbod init` | Identity; must match folder name. `umbod validate` flags drift. |
| `state` | PI override or LLM auto-update | The FSM state (§4). |
| `priority` | PI (`umbod priority`) | Drives topic-selection ranking on wake. |
| `review_cadence` | PI | `per-cycle` requests review after every cycle; `on-milestones` only on cycle outcomes that mark a milestone. |
| `stall_threshold` | PI | Per-topic stall counter ceiling. Default 3; raise for slow topics, lower for time-critical. |
| `escalation_reason` | LLM | One-line reason when `outcome: escalated`. |
| `proposed_resolution` | LLM | True when LLM thinks the topic is complete. PI confirms by setting `state: closed`. |

**Computed live, NOT stored** (no cache fields → no drift):

- `last_cycle` ← highest `N` such that `cycles/cycle-N/HANDOFF.md` exists
- `last_cycle_at` ← `mtime` of the highest-numbered `HANDOFF.md`
- `last_pi_signal_at` ← `max(mtime)` over the four top-level files

mtimes here are used only for ordering wake-ups; they are never the basis
for auto-flip decisions (§5).

## 4. State machine

Seven states. Triggers are listed below; the actual mechanism (which CLI
command fires which transition) is in `cycle-protocol.md`.

```mermaid
stateDiagram-v2
    [*] --> needs_pi_review: umbod init
    active --> needs_pi_review: LLM finish-cycle (per cadence)
    active --> blocked: LLM umbod ask (open Q)
    needs_pi_review --> pi_reviewed: umbod ack (explicit)
    needs_pi_review --> active: content resolution signal (auto-flip)
    pi_reviewed --> active: umbod begin-cycle (consumes input)
    pi_reviewed --> paused: umbod pause
    pi_reviewed --> closed: umbod close
    blocked --> active: every hard Q answered (auto-flip)
    active --> stalled: N cycle-done w/o resolution signal
    stalled --> active: umbod resume (only)
    active --> paused: umbod pause
    paused --> active: umbod resume
    active --> closed: umbod close
    needs_pi_review --> closed: umbod close
    blocked --> closed: umbod close
    paused --> closed: umbod close
    stalled --> closed: umbod close
    closed --> active: umbod reopen --confirm
```

| State | Meaning | Picked up on wake? | Set by |
|-------|---------|--------------------|--------|
| `active` | Work it. | yes | PI override; `begin-cycle` consuming `pi-reviewed`; auto-flip from `needs-pi-review` (content signal) or `blocked` |
| `needs-pi-review` | Freshly scaffolded by `umbod init` (onboarding gate — awaiting first PI review), or LLM finished a cycle (per-cycle cadence), or hit a milestone. | no | `umbod init`; LLM at `finish-cycle` |
| `pi-reviewed` | PI ran `umbod ack`: their input is waiting for the LLM to pick up. Picked up like `active` and consumed back to `active` at `begin-cycle`. | yes | PI (`umbod ack`) |
| `blocked` | An open hard question is in `QUESTIONS.md`. | no | LLM mid-cycle via `umbod ask` |
| `paused` | PI parked the topic. | no | PI (`umbod pause`) |
| `stalled` | N consecutive `cycle-done` outcomes without a resolution-shaped PI signal — the deferred-decision brake. | no | LLM auto-set at `finish-cycle`; only `umbod resume` exits |
| `closed` | Done. | no, ever | PI (`umbod close`) |

`umbod wake` evaluates auto-flips before topic selection, so freshly
flipped topics become eligible the same wake-up. `pi-reviewed` is itself
not auto-flipped at wake — it is already eligible and is consumed to
`active` only when `begin-cycle` starts the cycle that incorporates the
PI input.

## 5. Auto-flip rules

Auto-flip is the mechanism that lets the PI resume a topic by doing the
natural thing — answering, revising, posting `re:` feedback — instead of
running an explicit "resume" command. State and content stay coupled.

Explicit `umbod ack` is **not** an auto-flip: it sets the persisted
`pi-reviewed` state synchronously (see §4) rather than leaving a signal to
be inferred at the next wake. The signals below are the *content* edits the
PI makes without running a command, which still auto-resume the topic.

**Content-hash predicate (sync-safe).** mtime is unreliable on iCloud,
Dropbox, and VirtioFS shares: sync events rewrite mtimes without content
changes. The CLI snapshots PI files at `begin-cycle` into a hidden ref
(`refs/umbod/snapshots/<topic>/<NNN>`) and compares **content hashes**
against the current files at `wake`.

**Resolution-shaped signals.** Only these auto-flip `needs-pi-review →
active`:

| Class | Detection | Resolution-shaped? |
|-------|-----------|--------------------|
| `QuestionAnswered` — an open Q in `QUESTIONS.md` got a non-empty `*answer:*` | content-hash + parse | yes |
| `IntentRevised` — `INTENT.md` content-hash changed | content-hash | yes |
| `InboxReCycle` — `INBOX.md` got a new entry tagged `re: cycle-NNN[/path]` | regex on INBOX | yes |
| `Ambient` — bare `INBOX.md` entry, untagged | content-hash | **no** — noted but does not auto-resume |
| `None` — no PI activity since snapshot | (nothing) | no |

The `Ambient` exclusion is load-bearing: it prevents low-value cycles
around a deferred decision just because the PI dropped an unrelated note.

**The rules:**

1. `needs-pi-review → active` iff any **resolution-shaped** content signal
   above was observed since the snapshot at `begin-cycle` of the most recent
   cycle. (Explicit `umbod ack` instead lands the topic in `pi-reviewed`,
   which is consumed to `active` at `begin-cycle`.)
2. `blocked → active` iff every **hard** Q in `QUESTIONS.md` has a non-empty
   `*answer:*` block (open-iff-empty rule, §6). Soft questions do not gate.
3. `stalled` does **NOT** auto-flip. Only `umbod resume <topic>` exits this
   state — forces explicit PI acknowledgement of the stall.
4. `pi-reviewed` is **NOT** auto-flipped at wake. It is already wake-eligible
   and is consumed to `active` by `begin-cycle`.

**Stall-counter mechanics.** A hidden per-topic counter
`cycle-done-without-resolution`:

- Increments at `finish-cycle` when `outcome == cycle-done` and no
  resolution-shaped signal occurred during the cycle.
- Resets to 0 on any resolution-shaped signal, and by `umbod ack` (which is
  itself a resolution). Because `ack` no longer leaves a persistent marker,
  this reset is a one-time event — the brake resumes climbing on the next
  unresolved cycle and is never permanently defeated.
- At `stall_threshold` (default 3): `state → stalled`, `wake` skips the
  topic until `umbod resume`.

`umbod status` and `umbod questions` surface the counter so the PI sees the
yellow warning *before* the stall fires.

## 6. QUESTIONS.md format

Strict schema; required for algorithmic detection of open questions. Each
question is an `## Q-NNN <prompt>` H2 with two metadata lines.

```markdown
# Questions

## Q-001 Does the disulfide pattern in CRP-X match the canonical knot?
*asked: cycle-002*
*answer:*

## Q-002 Concentration range for the binding assay?
*asked: cycle-003*
*answer:* 1 nM to 10 µM, log-spaced. — PI, 2026-05-04
```

Parsing rules:

| Rule | Detail |
|------|--------|
| Question ID | `## Q-NNN` (zero-padded, three digits). Auto-incremented by `umbod ask`. |
| `*asked:*` line | `cycle-NNN` of the cycle that asked. Single line. |
| `*answer:*` line | The PI answers via `umbod questions --topic <t> --id <Q-NNN> --answer "..."`. The CLI writes `<text> — PI, <UTC date>` atomically. Hand-editing the file directly is allowed as a fallback (e.g. for multi-paragraph answers) but the `umbod` path is preferred because it validates the whole file first and signs automatically. |
| Open ↔ answered | A Q is **open iff** the `*answer:*` block is empty/whitespace. **Answered iff** any non-blank content follows. No `[open]/[answered]` tag — content presence IS the state. |
| Authoring discipline | LLM asks via `umbod ask`. PI answers via `umbod questions --answer` (or hand-edits as a fallback). LLM never edits an existing question. Pass `--overwrite` to replace an existing answer; `--append` to add a follow-up line below. |
| Validation | `umbod validate` flags missing Q-ID, duplicate ID, missing `*asked:*` or `*answer:*` lines. |

Open questions hard-block the topic: `umbod begin-cycle` refuses to start
a new cycle until every open Q is answered or escalated.

## 7. INBOX.md format

`INBOX.md` is the freeform PI-append channel. The schema is intentionally
minimal: one entry per append, separated by blank lines. Tags on the
first line of an entry are interpreted by the CLI.

```markdown
# Inbox

re: cycle-002 — the disulfide answer is fine; can you also check oxidation state?

Quick note: the new dataset from collaborator B arrived in data/2026-05/.

re: cycle-002/HANDOFF.md — the next-decision phrasing was unclear; rephrase.
```

Rules:

| Rule | Detail |
|------|--------|
| Append-only by PI | Either by editing the file or via `umbod inbox <topic> --append "<text>"` (atomic, race-safe). |
| LLM-consumed | LLM reads, files items into next-cycle work or into `QUESTIONS.md`, then runs `umbod inbox-ack --items i1,i2,...`; the CLI atomically clears acked items. |
| `re: cycle-NNN[/path]` prefix | Tags an entry as referencing a finalized cycle. Counts as the `InboxReCycle` resolution-shaped signal (§5). The optional `/path` narrows to a sub-artifact. |
| Untagged entries | Counted as `Ambient` — not resolution-shaped; do not auto-flip `needs-pi-review`. |

The two-phase ack model (LLM declares what it filed; CLI clears
atomically) means the PI can see in the next cycle's `WORKLOG.md` exactly
which items were consumed and how.

## 8. Cycle dir immutability

Once `umbod finish-cycle` writes `cycles/cycle-NNN/{HANDOFF,WORKLOG,ARTIFACTS}.md`,
those files are read-only. The pre-commit hook checks content hashes
against the cycle's tag (`cycle/<topic-slug>/NNN`) and rejects commits
that mutate finalized cycle files.

```mermaid
flowchart LR
    BC[umbod begin-cycle] --> WORK[execute cycle]
    WORK --> FC[umbod finish-cycle]
    FC --> IM[cycles/cycle-NNN/* sealed]
    IM -.PI wants to comment.-> INBOX[append to INBOX.md with 're: cycle-NNN']
    INBOX --> NEXT[LLM picks up next wake]
```

The "one cycle = one immutable diff" property is load-bearing for
reproducibility and replay (`git checkout cycle/<topic>/003` reproduces
the cycle exactly). PI critique still has a channel — it just goes
through `INBOX.md`, not by editing history.

## 9. The `_errands` convention

`__threads__/_errands/` is a conventional low-ceremony topic that the PI
creates manually with `umbod init _errands`, exactly like any other topic —
nothing auto-creates it. It holds one-line tasks that don't deserve a
dedicated topic: draft an email, summarize a paper, fact-check a claim,
chase a citation.

Same protocol — STATUS / INTENT / INBOX / QUESTIONS / cycles — lower
ceremony in practice:

- `INTENT.md` is a one-liner: "ad-hoc errands that don't warrant a topic."
- The PI just appends to `INBOX.md`: `umbod inbox _errands --append "draft reply to JST PO about deadline"`.
- A freshly-created `_errands` topic — like any topic — starts in
  `needs-pi-review` (§4) and needs one PI signal before its first wake
  pickup: `umbod ack` or an `INTENT.md` edit. A bare `INBOX.md` append is
  classified `Ambient` (§5) and does **not** auto-flip it. After that first
  acknowledgement, the LLM picks up errands like any other topic on wake.
- Each errand resolves in ≤1 cycle by convention; if one starts to grow,
  promote it to its own topic via `umbod init <slug>`.

No new commands; `_errands` is purely a naming + workflow convention
layered on the existing topic mechanism.

## 10. What lives at project root

Threads track the **conversation about the work**. The work itself lives
at project root, untouched by the protocol.

| Location | Owns |
|----------|------|
| `<project>/<work paths>/` | The actual deliverables: code, manuscripts, datasets, figures, drafts |
| `__roadmap__/<campaign>/` | Work-decomposition graphs (when complex enough to warrant; see `managing-roadmaps`) |
| `__reports__/<topic>/` | Stakeholder-reviewable per-cycle reports (see `writing-reports`) |
| `__threads__/<topic>/` | The cycle log: state, intent, ambient signals, ledger, immutable per-cycle handoffs |

Explicit non-overlap rules:

- A thread's `cycles/cycle-NNN/ARTIFACTS.md` **points to** project-root
  paths and `__reports__/` paths. It does not embed them.
- Project files are **never** copied into a thread directory. If the LLM
  needs to discuss a draft, it references the path; it does not duplicate
  the content.
- A roadmap is not a thread and a thread is not a roadmap.
  `managing-roadmaps` owns `__roadmap__/`; `umbod` owns
  `__threads__/`. A topic may have both — the thread tracks cycles, the
  roadmap tracks leaf decomposition. `HANDOFF.md.roadmap_refs` links them.

This boundary keeps the thread directory bounded (one thread = O(cycles)
small files) and keeps project content authoritative in one place.

## See also

- `cycle-protocol.md` — wake → diff → begin-cycle → execute → finish-cycle,
  with the exact triggers for each FSM transition.
- `git-discipline.md` — `topic/<slug>` branches, begin-cycle checkout,
  `cycle/<topic>/NNN` tags, the pre-commit hook, merge-on-close.
