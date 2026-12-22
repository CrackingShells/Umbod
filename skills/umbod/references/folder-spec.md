# Folder Spec

The canonical layout of a `__threads__/<topic>/` directory: which files exist,
who writes them, the schema of `STATUS.md`, the seven-state FSM, selection
eligibility and the derived-blocked rule, and the `_errands` convention.
This document is the substrate spec. For per-cycle execution see
`cycle-protocol.md`; for branching see `git-discipline.md`.

## Contents

- 1. Layout
- 2. Role asymmetry
- 3. STATUS.md schema
- 4. State machine
- 5. Selection eligibility and the stall-counter signal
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
        ├── INBOX.md              — PI notes, written via `umbod inbox`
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
| `STATUS.md` | explicit overrides → `paused` / `closed` / `active`; priority; `stall_threshold`; `review_cadence`; `ack` → `pi-reviewed` | auto-updates after every cycle: `state` (→ `needs-pi-review`, or `stalled` at the brake, or stays `active` under `on-milestones`), `escalation_reason`, `proposed_resolution` |
| `INTENT.md` | initial brief + revisions (each revision is a resolution-shaped signal) | reads only |
| `INBOX.md` | adds, edits and removes notes via `umbod inbox -t <t> "..."` / `-i <N-NNN> --add\|--replace\|--remove`; never hand-edits | reads, acks via `umbod inbox-ack`, never edits in place |
| `QUESTIONS.md` | answers/dismisses/clears via `umbod answer -t <t> -i <Q-NNN> "..." [--replace\|--add\|--dismiss\|--clear]` (auto-signs with PI + date); hand-editing is the documented fallback | asks via `umbod ask` (auto-incremented Q-NNN); revises/withdraws its own open questions via `umbod ask --revise`/`--withdraw`; never hand-edits |
| `cycles/cycle-NNN/*` | reads only | `WORKLOG.md` authored in place from `begin-cycle`; `HANDOFF.md`/`ARTIFACTS.md` written at `finish-cycle`; all three immutable after seal |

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
| `topic` | `umbod init` | Identity; it must equal the folder name. `umbod validate` reports a difference as `status-topic-mismatch`. |
| `state` | PI override or LLM auto-update | The FSM state (§4). |
| `priority` | PI (`umbod priority`) | Drives topic-selection ranking at `umbod next`. |
| `review_cadence` | PI | `per-cycle` requests review after every cycle; `on-milestones` only on cycle outcomes that mark a milestone. |
| `stall_threshold` | PI | Per-topic stall counter ceiling. Default 3; raise for slow topics, lower for time-critical. |
| `escalation_reason` | LLM | One-line reason when `outcome: escalated`. |
| `proposed_resolution` | LLM | True when LLM thinks the topic is complete. PI confirms by setting `state: closed`. |

**Computed live, NOT stored** (no cache fields → no drift):

- `last_cycle` ← highest `N` such that `cycles/cycle-N/HANDOFF.md` exists
- `last_cycle_at` ← `mtime` of the highest-numbered `HANDOFF.md`
- `last_pi_signal_at` ← `max(mtime)` over the four top-level files

mtimes here are used only for ranking candidates at `umbod next`; they are
never the basis for eligibility or state-transition decisions (§5) —
those are content-hash- or count-based, never mtime-based.

## 4. State machine

Seven states. Triggers are listed below; the actual mechanism (which CLI
command fires which transition) is in `cycle-protocol.md`.

```mermaid
stateDiagram-v2
    [*] --> needs_pi_review: umbod init
    active --> needs_pi_review: LLM finish-cycle (per cadence)
    needs_pi_review --> pi_reviewed: umbod ack (explicit — the only way out of needs-pi-review)
    pi_reviewed --> active: umbod begin-cycle (consumes input)
    pi_reviewed --> paused: umbod pause
    pi_reviewed --> closed: umbod close
    active --> stalled: N cycle-done w/o resolution signal
    stalled --> active: umbod resume (only)
    active --> paused: umbod pause
    paused --> active: umbod resume
    active --> closed: umbod close
    needs_pi_review --> closed: umbod close
    paused --> closed: umbod close
    stalled --> closed: umbod close
    closed --> active: umbod reopen --confirm
    blocked --> paused: umbod pause (legacy topics only)
    blocked --> closed: umbod close (legacy topics only)
```

| State | Meaning | Selected by `umbod next`? | Set by |
|-------|---------|---------------------------|--------|
| `active` | Work it (subject to the hard-question check below). | yes, if zero open hard questions | PI override; `begin-cycle` consuming `pi-reviewed` |
| `needs-pi-review` | Freshly scaffolded by `umbod init` (onboarding gate — awaiting first PI review), or LLM finished a cycle (per-cycle cadence, or a milestone outcome under `on-milestones`). | **never** — always excluded ("run `umbod ack`"), regardless of file edits | `umbod init`; LLM at `finish-cycle` |
| `pi-reviewed` | PI ran `umbod ack`: their input is waiting for the LLM to pick up. Selected exactly like `active` (same hard-question check) and consumed back to `active` at `begin-cycle`. | yes, if zero open hard questions | PI (`umbod ack`) |
| `blocked` | **Legacy only.** Nothing in the current CLI writes this state any more — kept solely so `umbod validate`/the STATUS parser don't choke on a pre-existing `STATUS.md` from before this migration. | never | nothing (dead as an output) |
| `paused` | PI parked the topic. | no | PI (`umbod pause`) |
| `stalled` | N consecutive `cycle-done` outcomes without a resolution-shaped PI signal — the deferred-decision brake. | no | LLM auto-set at `finish-cycle`; only `umbod resume` exits |
| `closed` | Done. | no, ever | PI (`umbod close`) |

`umbod next` is a pure read-only predicate, evaluated fresh on every
invocation — there is no flip step before it and no persisted-state
mutation as a side effect of selection. `needs-pi-review` is *never*
reactivated by a file edit (a PI revision to `INTENT.md`, an `INBOX.md`
append, an answered question — none of it): the PI must run `umbod ack`
explicitly, which is the only edge out of `needs-pi-review`. Once acked,
`pi-reviewed` is eligible exactly like `active`; it is consumed to
`active` only when `begin-cycle` starts the cycle that incorporates the
PI input.

`begin-cycle` enforces the same eligibility as `umbod next`: a fresh
cycle opens only from `active` or `pi-reviewed` (every other row of the
table above is refused with `E_REFUSED`, naming the state), and only with
zero open hard questions (§5). `--resume` of an already-open cycle is the
one exemption.

## 5. Selection eligibility and the stall-counter signal

There is no auto-flip step any more: no CLI invocation enumerates every
topic and mutates STATUS as a side effect of scanning for PI activity.
Reactivation and the hard-question gate are two independent, narrower
mechanisms, and neither of them is a background scan:

1. **Reactivating `needs-pi-review`** is **always** an explicit PI action:
   `umbod ack`. No file edit — not answering a question, not revising
   `INTENT.md`, not an `INBOX.md` append — reactivates a `needs-pi-review`
   topic by itself. `umbod next` excludes it (reason: `"run \`umbod
   ack\`"`) until the PI runs that command (§4's state table).
2. **Selection eligibility** for `active`/`pi-reviewed` topics is
   additionally gated, at every `umbod next` call, by a **derived**,
   read-only check: zero open hard questions in `QUESTIONS.md` (§6's
   open-iff-empty rule). This is computed fresh on every call — not
   cached, not flipped, not a STATUS field. Answering the last open hard
   question makes the topic selectable on the very next `umbod next`
   call; there is no separate "unblock" command and no `blocked` state
   is ever written (§4). `begin-cycle` applies this same check, and the
   state check of §4, to a fresh cycle after its checkout and sync and
   before any cycle write; it refuses when a hard question is open,
   naming the open hard-question ids. Soft open questions never refuse.

Content-hash comparison (sync-safe) is still how the CLI diffs PI
activity, but it now drives only the **stall counter**, never
reactivation. mtime is unreliable on iCloud, Dropbox, and VirtioFS
shares: sync events rewrite mtimes without content changes. The CLI
snapshots PI files at `begin-cycle` into a hidden ref
(`refs/umbod/snapshots/<topic>/<NNN>`) and, at the *next*
`finish-cycle`, compares **content hashes** against the current files to
classify what happened since that snapshot.

**Resolution-shaped signals (stall-counter input only).** `umbod
finish-cycle` classifies PI activity since the `begin-cycle` snapshot
into one of these classes. The classification no longer flips any
STATUS field — it only decides whether the stall counter increments or
resets:

| Class | Detection | Resolution-shaped? |
|-------|-----------|--------------------|
| `QuestionAnswered` — an open Q in `QUESTIONS.md` got a non-empty `*answer:*` | content-hash + parse | yes |
| `IntentRevised` — `INTENT.md` content-hash changed | content-hash | yes |
| `InboxReCycle` — `INBOX.md` got a new entry tagged `re: cycle-NNN[/path]` | regex on INBOX | yes |
| `Ambient` — bare `INBOX.md` entry, untagged | content-hash | **no** — noted but does not reset the stall counter |
| `None` — no PI activity since snapshot | (nothing) | no |

The `Ambient` exclusion is load-bearing: it prevents the stall counter
from silently resetting just because the PI dropped an unrelated note.

**The rules:**

1. `needs-pi-review → pi-reviewed` happens **only** via explicit `umbod
   ack` — never from a content signal. `pi-reviewed → active` happens
   only via `umbod begin-cycle` consuming the topic it opens a cycle for.
2. Hard-question exclusion (the reason `umbod next` reports for a topic
   with an open hard Q) is **derived** at every selection/display call
   from `count_open_hard_questions` — not a persisted `blocked → active`
   FSM edge. There is nothing to "flip back": the derived reason simply
   stops applying once every hard Q is answered.
3. `stalled` does **NOT** auto-flip. Only `umbod resume <topic>` exits this
   state — forces explicit PI acknowledgement of the stall.
4. `pi-reviewed` is selection-eligible exactly like `active` (rule 2
   applies identically) and is consumed to `active` by `begin-cycle`.

**Stall-counter mechanics.** A hidden per-topic counter
`cycle-done-without-resolution`, updated at `finish-cycle`:

- Increments when `outcome == open` and the classification above is
  `Ambient` or `None`.
- Resets to 0 otherwise (any resolution-shaped signal, or any outcome
  other than `open`), and by `umbod ack` (which is itself a resolution).
  Because `ack` no longer leaves a persistent marker, this reset is a
  one-time event — the brake resumes climbing on the next unresolved
  cycle and is never permanently defeated.
- At `stall_threshold` (default 3): `finish-cycle` sets `state →
  stalled`; `umbod next` excludes the topic until `umbod resume`.

`umbod status` and `umbod questions` surface the counter so the PI sees the
yellow warning *before* the stall fires.

## 6. QUESTIONS.md format

Strict schema; required for algorithmic detection of open questions. Each
question is an `## Q-NNN <prompt>` H2 followed by, in order: an optional
`*asked:*` line, an optional `*priority:*` line, an optional
`*dismissed:*` tombstone, then the required `*answer:*` line.

```markdown
# Questions

## Q-001 Does the disulfide pattern in CRP-X match the canonical knot?
*asked: cycle-002*
*answer:*

## Q-002 Concentration range for the binding assay?
*asked: cycle-003*
*priority: soft*
*answer:* 1 nM to 10 µM, log-spaced. — PI, 2026-05-04

## Q-003 ~~Should we widen scope to mutants?~~
*priority: soft*
*dismissed: Question was dismissed by the PI on 2026-08-12. Last cycle prior to dismissal was: cycle-004 — PI, 2026-08-12*
*answer:*
```

Parsing rules:

| Rule | Detail |
|------|--------|
| Question ID | `## Q-NNN` (zero-padded, three digits). Auto-incremented by `umbod ask`. |
| `*asked:*` line | `cycle-NNN` of the cycle that asked. Single line. Omitted for a question asked before any cycle exists. |
| `*priority:*` line | `soft` (default, non-blocking) or `hard` (blocking; see §4–5). Omitted on legacy questions authored before this field existed — those parse as `hard`, preserving the pre-priority blocking semantic. |
| `*dismissed:*` tombstone | `*dismissed: <reason> — <PI\|agent>, <date>*`, present iff the question was dismissed (PI, via `umbod answer --dismiss`) or withdrawn (agent, via `umbod ask --withdraw`) — the actor label in the signature suffix is how a reader tells the two apart. Its presence is authoritative for the `dismissed` status regardless of whether an `*answer:*` also exists underneath it. The H2 prompt is wrapped in `~~…~~` strikethrough purely as a visual echo of the tombstone — the tombstone line, not the strike, is what parsing keys off. |
| `*answer:*` line | Required; empty iff no answer yet. The PI writes it via `umbod answer -t <t> -i <Q-NNN> "..."`, which writes `<text> — PI, <UTC date>` atomically (`--replace` overwrites, `--add` appends a further signed line below). Hand-editing the file directly is allowed as a fallback (e.g. for multi-paragraph answers) but the `umbod` path is preferred because it validates the whole file first and signs automatically. |
| Status (open / answered / dismissed) | Three-way, precedence **dismissed > answered > open**. **Dismissed iff** a `*dismissed:*` tombstone is present — regardless of the answer block. Else **answered iff** the `*answer:*` block has non-blank content. Else **open**. No inline `[open]/[answered]/[dismissed]` tag — line presence IS the state. |
| Authoring discipline | LLM asks new questions via `umbod ask`. PI answers, replaces, dismisses, or clears via `umbod answer` (or hand-edits as a fallback). **The LLM is not locked out of every existing question** — `umbod ask --revise -i <Q-NNN>` edits the prompt/priority of its own still-*open* question in place, and `umbod ask --withdraw -i <Q-NNN>` retracts one, mirroring the PI's `--dismiss`; both are refused on an answered or dismissed question, so a settled record is still never rewritten. Outside `--revise`/`--withdraw`, the LLM never touches an existing question directly. |
| Validation | `umbod validate` flags missing Q-ID, duplicate ID, missing `*answer:*` line. |

Open hard questions exclude the topic from `umbod next` selection (§4–5),
and `umbod begin-cycle` applies the same check to a fresh cycle: it
refuses with `E_REFUSED`, naming the open hard-question ids, before any
cycle directory, snapshot ref or STATUS write. `begin-cycle --resume` of an
already-open cycle is exempt, so a hard question raised inside a cycle
with `umbod ask --hard` does not strand it. Open soft questions never
refuse. A dismissed question (regardless of priority) is not open, so it never
contributes to that count either — dismissing the last open hard
question makes the topic selectable again exactly as answering it would.

## 7. INBOX.md format

`INBOX.md` is the PI's note channel to the agent, written only through
`umbod inbox`. Entries are blocks separated by blank lines. umbod
writes each one as a key line, a UTC timestamp line, then the body;
blank lines inside the PI's text are collapsed so an entry is always
one block. A `re: cycle-NNN` tag, when present, is the first body line.

```markdown
# Inbox

N-001
2026-05-12T09:14:03+00:00
re: cycle-002 — the disulfide answer is fine; can you also check oxidation state?

N-002
2026-05-12T09:20:41+00:00
Quick note: the new dataset from collaborator B arrived in data/2026-05/.
```

Rules:

| Rule | Detail |
|------|--------|
| Written only via `umbod inbox` | `umbod inbox -t <topic> "<text>" [--re-cycle N]` adds an entry; `-i N-NNN --add\|--replace\|--remove` edits one. Writes are atomic and race-safe (blocking lock), and leave every other entry byte-identical. The file is not hand-edited. |
| Keys are per round | `N-NNN` is minted as max+1 over the entries currently in the file. After `inbox-ack` drains the file, numbering restarts, so a key names an entry only until it is consumed. |
| Ids are content hashes | `umbod show --json` gives each entry an `id`: the SHA-256 of its trimmed block. It changes whenever the entry is edited. |
| LLM-consumed | LLM reads, files items into next-cycle work or into `QUESTIONS.md`, then runs `umbod inbox-ack --items <id>,...`; the CLI atomically clears acked items. Agents pass the `id`, which is refused if the entry changed since it was read; a bare `N-` key is accepted without that check. |
| `re: cycle-NNN[/path]` tag | Tags an entry as referencing a finalized cycle. Counts as the `InboxReCycle` resolution-shaped signal (§5). The optional `/path` narrows to a sub-artifact. |
| Untagged entries | Counted as `Ambient` — not resolution-shaped, so they do not reset the stall counter (§5). No `INBOX.md` entry, tagged or not, reactivates `needs-pi-review` — only explicit `umbod ack` does. |
| Legacy blocks | Blocks written before keys existed (no key and timestamp header) stay readable and ackable by `id`, but `-i` cannot target them. |

The two-phase ack model (LLM declares what it filed; CLI clears
atomically) means the PI can see in the next cycle's `WORKLOG.md` exactly
which items were consumed and how.

## 8. Cycle dir immutability

`umbod begin-cycle` creates `cycles/cycle-NNN/WORKLOG.md` writable, and
the agent edits it in place as the cycle proceeds — it is a tracked,
committed file from the start, not a late arrival. `umbod finish-cycle`
writes `HANDOFF.md` and `ARTIFACTS.md` alongside it and seals all three:
`WORKLOG.md` is sealed as authored (refusing first if it was never
touched this cycle), `HANDOFF.md` and `ARTIFACTS.md` are written fresh.
Once sealed, `cycles/cycle-NNN/{HANDOFF,WORKLOG,ARTIFACTS}.md` are
read-only. The pre-commit hook protection is keyed on tagged cycles
(`cycle/<topic-slug>/NNN`): it rejects commits that stage paths under a
tagged cycle directory, and `umbod validate` compares each tagged cycle's
content hash with the one stored at
`refs/umbod/cycle-hashes/<topic-slug>/NNN`. A tagged cycle whose hash ref
is absent from the repository (a clone fetches tags, not `refs/umbod/*`)
is reported as an advisory and is not hash-checked.

```mermaid
flowchart LR
    BC[umbod begin-cycle] --> WORK[execute cycle]
    WORK --> FC[umbod finish-cycle]
    FC --> IM[cycles/cycle-NNN/* sealed]
    IM -.PI wants to comment.-> INBOX[umbod inbox --re-cycle NNN]
    INBOX --> NEXT[umbod next picks it up next cycle]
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
- The PI just adds to `INBOX.md`: `umbod inbox -t _errands "draft reply to JST PO about deadline"`.
- A freshly-created `_errands` topic — like any topic — starts in
  `needs-pi-review` (§4) and needs an explicit `umbod ack` before its
  first pickup by `umbod next` — an `INTENT.md` edit or an `INBOX.md`
  append does **not** reactivate it by itself (§5); only `ack` does.
  After that first acknowledgement, `umbod next` picks up errands like
  any other topic.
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

A project root, in this sense, is just "wherever `__threads__/` lives" —
`umbod` otherwise defaults to the current directory. The PI can name a
project root once via `umbod project <name> --add <path> --confirm`
(registered in `~/.config/umbod/projects.toml`) and thereafter address
it from anywhere with `--project <name>`, or point at a path directly
with `--directory <path>` without registering it at all. `umbod
discover <path> [--recursive]` batch-finds and registers every
`__threads__/`-bearing directory under `path` in one pass. This is
PI-side bookkeeping, orthogonal to the thread/roadmap/report boundary
above — see `../scripts/umbod/docs/cli.md` §2 and §9.

## See also

- `cycle-protocol.md` — next → read manifest → diff → begin-cycle →
  execute → finish-cycle, with the exact triggers for each FSM transition.
- `git-discipline.md` — `topic/<slug>` branches, begin-cycle checkout,
  `cycle/<topic>/NNN` tags, the pre-commit hook, the cycle-boundary
  merge-back.
