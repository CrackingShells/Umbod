# wkas CLI

Full command reference for the `wkas` binary — the working-async runtime that
algorithmically enforces the topic FSM, folder protocol, and cycle invariants
so the LLM does not have to internalize them. For the substrate schema see
`../../../references/folder-spec.md`; for the per-cycle script see `../../../references/cycle-protocol.md`; for the
branching/tag conventions see `../../../references/git-discipline.md`; for the outcome discipline
that drives `finish-cycle` see `../../../references/honesty-contract.md`; for the verifier
sub-agent referenced under `finish-cycle` see `../../../references/verifier-mandate.md`.

The surface is grouped into five audience buckets, visible in `wkas --help`
via clap `next_help_heading`:

- **PI lifecycle** — topic creation, pause/resume, close/reopen, priority
- **PI read** — dashboards and inspection commands
- **PI signaling** — review acknowledgement and inbox append
- **LLM cycle** — wake → diff → begin-cycle → finish-cycle → abort-cycle
- **LLM signaling** — ask, inbox-ack

**Shared** is a tag, not a sixth bucket. Several commands are intended to be
useful from either side (`validate`, `log`, `search-reports`, `questions`,
`status`, `show`); each is listed under its primary clap heading and
marked `Shared` in the quick-reference table below.

## PI working branch (`wkas.pi.branch`)

The branch that `wkas` treats as the PI's canonical checkout is configurable
per repo via the git config key `wkas.pi.branch` (default: `main`). Set it
with `git config wkas.pi.branch dev` to switch a repo whose integration
branch is `dev` rather than `main`. This mirrors the `wkas.agent.*`
per-repo pattern for agent identity. The setting governs:

- **PI HEAD gate**: `ack`, `inbox`, `pause`, `resume`, `reopen`, `close`,
  `priority`, `repair`, and `questions` (write mode) all require HEAD to be
  on the PI working branch; invoking from a `topic/<slug>` worktree is
  refused.
- **`wkas init`**: scaffolds the topic files on the PI working branch and
  cuts `topic/<slug>` from it.
- **Cycle-boundary merges**: `begin-cycle` syncs `<pi-branch> → topic/<slug>`;
  `finish-cycle` merges `topic/<slug> → <pi-branch>`.

## Contents

- 1. Quick reference
- 2. Global flags
- 3. Exit codes
- 4. PI lifecycle (`init`, `pause`, `resume`, `reopen`, `close`, `priority`)
- 5. PI read (`status`, `show`, `next`, `validate`, `repair`, `log`, `search-reports`)
- 6. PI signaling (`ack`, `inbox`, `questions`)
- 7. LLM cycle (`wake`, `diff`, `begin-cycle`, `finish-cycle`, `abort-cycle`)
- 8. LLM signaling (`ask`, `inbox-ack`)

## 1. Quick reference

Twenty-three commands. The audience tag is the *primary* caller; commands
tagged Shared are intended to be useful to both.

| Command | Audience | Purpose |
|---|---|---|
| `init` | PI | Scaffold a new topic dir on the PI working branch (default `main`) and cut `topic/<slug>`. |
| `pause` | PI | Park an active topic so it is skipped on `wake`. |
| `resume` | PI | Re-enter from `paused` or `stalled`. |
| `reopen` | PI | Re-enter a `closed` topic (requires `--confirm`). |
| `close` | PI | Mark a topic done; merge `topic/<slug>` into the PI working branch. |
| `priority` | PI | Set `priority: high|normal|low` in STATUS. |
| `status` | PI | Per-topic dashboard ("morning-coffee command"). |
| `show` | PI | Full STATUS, latest cycle outcome, open Qs, recent commits. |
| `next` | PI | Predict which topic the LLM will pick on the next `wake`. |
| `validate` | Shared | Validate every topic; with `--fix --confirm` repair. |
| `repair` | PI | Last-resort schema repair for a single topic. |
| `log` | Shared | Render a cycle's WORKLOG/HANDOFF without filesystem dives. |
| `search-reports` | Shared | Free-text search over `__reports__/`, with filters. |
| `ack` | PI | "Reviewed, looks good" — sets `needs-pi-review → pi-reviewed`; consumed to `active` at next `begin-cycle`. |
| `inbox` | PI | Atomic append to a topic's `INBOX.md`. |
| `questions` | Shared | Cross-topic question dashboard, filterable. |
| `wake` | LLM | Topic-selection pipeline; returns chosen topic, branch, and manifest paths (does not change cwd). |
| `diff` | LLM | Diff PI edits to INTENT/INBOX/QUESTIONS/STATUS across cycles. |
| `begin-cycle` | LLM | Open a new cycle (folds hard-block check + dir creation). |
| `finish-cycle` | LLM | Atomic end-of-turn artifact write + STATUS update + tag. |
| `abort-cycle` | LLM | Discard a partially-written cycle dir before tagging. |
| `ask` | LLM | Atomic append to `QUESTIONS.md` with auto-incremented Q-NNN. |
| `inbox-ack` | LLM | Acknowledge consumed INBOX items; CLI clears them atomically. |

## 2. Global flags

The top-level `Cli` parser carries two global flags that apply to every
subcommand:

- `--no-color` — disable ANSI color even when the terminal supports it.
  Applies to read commands; mutating commands always print a one-line
  summary regardless.
- `--json` — switch the read commands' formatted summaries to
  machine-readable JSON. Mutating commands also emit a JSON envelope when
  this is set, but the success/failure shape is the same regardless.
- `--version` — print the binary version and exit (clap built-in,
  propagated to subcommands).
- `--help` / `-h` — print the audience-grouped help.

> **`--force-hook` is not a global CLI flag.** It is a library-API
> parameter on the in-process handlers (used to override the pre-commit
> hook check during tests and bootstrap). The current binary does not
> surface it on the command line; if you need it you call into the
> library or set the documented environment escape hatch from the test
> harness. Treat it as future work for the CLI surface.

## 3. Exit codes

The taxonomy lives in `src/ux/error.rs` (`WkasError`). Every error variant
carries a stable string code (e.g. `E_SCHEMA`) and an exit code in
`1..=15`. Scripts may branch on either; the codes are part of the public
contract and will not be silently renamed.

| Exit | Stable code | Variant | Typical cause |
|------|-------------|---------|---------------|
| 0 | — | — | Success. |
| 1 | `E_VALIDATION` | `ValidationFailed` | `wkas validate` surfaced unrepaired violations (no `--fix`). |
| 2 | `E_SCHEMA` | `SchemaInvalid` | STATUS / INTENT / HANDOFF frontmatter failed schema validation. |
| 3 | `E_CONFLICT` | `Conflict` | Two writers raced on INBOX/QUESTIONS, or a libgit2 ref-update raced. |
| 4 | `E_NOTFOUND` | `NotFound` | Topic / cycle / file the caller named does not exist. |
| 5 | `E_CONCURRENT` | `ConcurrentEdit` | PI edited a file under the LLM's lock window (or vice versa). |
| 6 | `E_IO` | `IoError` | Underlying I/O failure (read, write, fsync, lock acquire). |
| 7 | `E_REFUSED` | `Refused` | Handler refused on policy grounds (FSM-illegal transition, missing `--confirm`, dirty worktree, …). |
| 8 | `E_ARGUMENT` | `InvalidArgument` | Slug failed regex, numeric flag out of range, mutually-exclusive flags both set. |
| 15 | `E_INTERNAL` | `Internal` | Catch-all for unexpected failures. |

The format on stderr is always `wkas: error[<code>]: <message>`. With
`--json`, the same information is emitted as the
`crate::ux::json::ErrEnvelope` shape.

### Commit authorship

`wkas` writes commits on behalf of two distinct roles — the human PI and
the LLM agent — and each commit is attributed to the role of the command
that produced it.

#### Role-to-identity model

| Role | Commands | Identity source |
|------|----------|-----------------|
| **PI** | `init`, `pause`, `resume`, `reopen`, `close`, `priority`, `ack` (7) | `--author` → git `user.name`/`user.email` → synthetic `wkas <wkas@invalid.local>` |
| **LLM agent** | `begin-cycle`, `finish-cycle`, `inbox-ack` (3) | `--author` → git `wkas.agent.name`/`wkas.agent.email` → synthetic `wkas <wkas@invalid.local>` |

The agent resolution chain **never falls back to `user.*`**: an unconfigured
agent degrades to the neutral `wkas` identity rather than being
misattributed to the human PI.

The cycle-boundary `--no-ff` merges (from `begin-cycle` and `finish-cycle`)
and the hidden `refs/wkas/*` snapshot commits carry the agent identity,
since they are produced by LLM cycle commands.

#### Resolution precedence

Both roles share the same three-tier precedence chain:

1. **`--author "Name <email>"`** (command-line override, highest precedence) —
   parsed from the git-standard `"A U Thor <author@example.com>"` form.
   Returns `E_ARGUMENT` (exit 8) when the string is malformed.
2. **Role-specific git config** — PI resolves `user.name`/`user.email`;
   the agent resolves `wkas.agent.name`/`wkas.agent.email`. Both-or-nothing:
   a half-configured pair is treated as unset and resolution falls through.
3. **Synthetic fallback** — `wkas <wkas@invalid.local>` so commits never
   fail on an unconfigured repo (test repos carry no identity by default).

#### Setting the agent identity

```bash
git config --local wkas.agent.name  "Claude Opus 4.5"
git config --local wkas.agent.email "noreply@anthropic.com"
```

Use `--local` so the config persists per-repo across the runtime's
ephemeral worktrees. Endpoints other than Anthropic/Claude should supply
their own `wkas.agent.email`.

#### The `--author` flag

All 10 committing commands accept `--author "Name <email>"` as a
command-line override with highest precedence:

- PI commands: `init`, `pause`, `resume`, `reopen`, `close`, `priority`, `ack`
- LLM commands: `begin-cycle`, `finish-cycle`, `inbox-ack`

#### Commit message shapes

Every message follows Conventional Commits and the `committing-changes`
skill's WHY-focused-body rule. The commit types `wkas` itself emits are:

| Type | Emitted by | Shape |
|------|------------|-------|
| `feat` | `wkas init` | `feat(<slug>): scaffold topic` (the four files appear on `main`) |
| `pi-ack` | `wkas ack` | `pi-ack(<slug>): <summary>` when STATUS/INTENT/INBOX/QUESTIONS differ from HEAD; otherwise no commit |
| `chore` | `wkas finish-cycle` | `chore(<slug>): close cycle-NNN` (the boundary commit; paired with the `cycle/<slug>/NNN` tag — see `../../../references/git-discipline.md` §4) |

PI acknowledgements are searchable by their type prefix:

```bash
git log --grep='^pi-ack' --oneline
```

Mid-cycle commits emitted by the LLM agent (multiple per cycle, per
`../../../references/git-discipline.md` §3) are governed by the `committing-changes` skill
directly and use whatever Conventional Commits type fits the change
(`feat` / `fix` / `docs` / `refactor` / …).

> **Note on the design plan's older mapping.** Earlier drafts of the plan
> reserved exit 2 for "no eligible topic" (`wake`) and exit 3/4 for
> specific `finish-cycle` / `begin-cycle` failures. The implementation
> consolidated those into the categorical taxonomy above:
> `wake` returning no eligible topic exits 0 with an explicit
> `no_eligible_topic` payload (it is not a failure); `finish-cycle`
> drift fires `E_CONCURRENT` (5); `begin-cycle` orphan-without-resume
> fires `E_REFUSED` (7). Branch on the stable code, not the exact
> integer, to insulate against future re-numbering inside the reserved
> band.

---

## 4. PI lifecycle

### `wkas init` — scaffold a new topic

**Audience**: PI

**Synopsis**: `wkas init <topic-slug>`

**Behavior**: Scaffolds the four PI files (`STATUS.md`, `INTENT.md`,
`INBOX.md`, `QUESTIONS.md`) into `<project>/__threads__/<slug>/` on
the PI working branch (default `main`; see `wkas.pi.branch`), alongside
an empty `cycles/` directory; commits them on the PI working branch with
`feat(<slug>): scaffold topic`; creates `topic/<slug>` from the PI
working branch HEAD; on first project use installs the pre-commit hook
and pins the snapshot ref namespace via
`gc.reflogExpireUnreachable.refs/wkas/snapshots = never`. The slug must
be kebab-case and unique under `__threads__/`.

`wkas init` does **not** provision a worktree of `topic/<slug>`. The
runtime that fires the cycle agent (Cowork / `claude --print` / cron)
provisions its own worktree at a path of its choosing when it
dispatches the agent (see `../../../references/git-discipline.md` §2). On the PI working branch,
the four files are visible to the PI directly; on `topic/<slug>` (and
any worktree of it the runtime spawns), the same files are inherited
from the scaffold commit.

**Flags**:
- `--author "Name <email>"`: override the commit author (default: git `user.*`). See "Commit authorship" above.

(`force_hook` exists as a library-API parameter on the in-process handler for test/bootstrap callers; it is not
a flag on the current `wkas init` command line.)

**Exit codes**:
- 0: topic created.
- 4 (`E_NOTFOUND`): repo root not located.
- 7 (`E_REFUSED`): slug already exists, or slug is reserved.
- 8 (`E_ARGUMENT`): slug failed the kebab-case regex.

**Examples**:

    $ wkas init crp-structure-function
    initialized __threads__/crp-structure-function/ on main; topic/crp-structure-function created

**See also**: `../../../references/folder-spec.md` §1 (layout), `../../../references/git-discipline.md` §1
(branch creation) and §2 (worktree ownership).

### `wkas pause` — park an active topic

**Audience**: PI

**Synopsis**: `wkas pause <topic>`

**Behavior**: Sets `state: paused` in `STATUS.md`. The next `wkas wake`
will skip the topic entirely. PI intent only — no cycle-time effects on
the substrate. Must run on the PI working branch (default `main`; see
`wkas.pi.branch`); invoking from a `topic/<slug>` worktree is refused.

**Flags**: none.

**Exit codes**:
- 0: paused.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic is `closed` (use `wkas reopen --confirm` first), or invoked off the PI working branch.

**Examples**:

    $ wkas pause crp-structure-function
    state: active → paused

**See also**: `../../../references/folder-spec.md` §4 (FSM).

### `wkas resume` — re-enter from paused or stalled

**Audience**: PI

**Synopsis**: `wkas resume <topic>`

**Behavior**: Flips `state: paused → active` or `state: stalled → active`.
This is the *only* exit from `stalled` — there is no auto-flip out of
stalled, by design (the deferred-decision brake; see `../../../references/folder-spec.md` §5).
Resets the per-topic stall counter. Must run on the PI working branch
(default `main`; see `wkas.pi.branch`); invoking from a `topic/<slug>`
worktree is refused.

**Flags**: none.

**Exit codes**:
- 0: resumed.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic is not in `paused` or `stalled` (would be a no-op), or invoked off the PI working branch.

**Examples**:

    $ wkas resume crp-structure-function
    state: stalled → active (stall counter reset)

**See also**: `../../../references/folder-spec.md` §4 (FSM), §5 (stall counter mechanics).

### `wkas reopen` — re-enter a closed topic

**Audience**: PI

**Synopsis**: `wkas reopen <topic> --confirm`

**Behavior**: Flips `state: closed → active`. `--confirm` is required
because reopening a closed topic crosses a deliberate boundary (the topic
branch was already merged into the PI working branch at close). If the topic
branch was deleted at close, `wkas reopen` re-creates `topic/<slug>` off the
PI working branch so future cycle commits have a place to land. Worktree
provisioning, as elsewhere, is the runtime's concern. Must run on the PI
working branch (default `main`; see `wkas.pi.branch`); invoking from a
`topic/<slug>` worktree is refused.

**Flags**:
- `--confirm`: required acknowledgement that reopen is intentional.

**Exit codes**:
- 0: reopened.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): `--confirm` missing, topic is not `closed`, or invoked off the PI working branch.

**Examples**:

    $ wkas reopen crp-structure-function --confirm
    state: closed → active (topic/crp-structure-function re-created off main)

**See also**: `../../../references/folder-spec.md` §4, `../../../references/git-discipline.md` §2.

### `wkas close` — mark a topic done

**Audience**: PI

**Synopsis**: `wkas close <topic>`

**Behavior**: Sets `state: closed`; runs a `--no-ff` merge of
`topic/<slug>` into the PI working branch (preserving the cycle topology);
on a clean merge, deletes the topic branch. The runtime is responsible for
cleaning up its own worktree of `topic/<slug>` if it created one;
`wkas close` does not remove worktrees. Prompts (or refuses, in
`--json` mode) if the topic was very recently active. Must run on the
PI working branch (default `main`; see `wkas.pi.branch`); invoking from
a `topic/<slug>` worktree is refused.

**Flags**: none on the current surface.

**Exit codes**:
- 0: closed and merged.
- 3 (`E_CONFLICT`): merge conflict on `--no-ff` into the PI working branch.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic was already closed, the PI working branch is dirty, or invoked off the PI working branch.

**Examples**:

    $ wkas close crp-structure-function
    merged topic/crp-structure-function into main (--no-ff); state → closed

**See also**: `../../../references/git-discipline.md` §1 (`--no-ff` rationale), §2 (worktree
ownership: runtime, not `wkas`).

### `wkas priority` — set topic priority

**Audience**: PI

**Synopsis**: `wkas priority <topic> <high|normal|low>`

**Behavior**: Updates `priority:` in `STATUS.md`. The new value drives
topic-selection ranking on the next `wkas wake` — there is no in-flight
rebalance of an active cycle. Must run on the PI working branch (default
`main`; see `wkas.pi.branch`); invoking from a `topic/<slug>` worktree is
refused.

**Flags**: none. The level is a positional `value_enum`.

**Exit codes**:
- 0: priority updated.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): invoked off the PI working branch.
- 8 (`E_ARGUMENT`): level not one of `high`/`normal`/`low`.

**Examples**:

    $ wkas priority grant-2026-jst high
    priority: normal → high

**See also**: `../../../references/folder-spec.md` §3 (STATUS schema).

---

## 5. PI read

### `wkas status` — per-topic dashboard

**Audience**: PI

**Synopsis**: `wkas status [--detailed]`

**Behavior**: Lists every topic with its state, priority, last-cycle
number, mtime of last PI signal, and the stall counter. The
"morning-coffee command" — the one a PI runs to plan the day. Computed
live from filesystem ground truth; no caches.

**Flags**:
- `--detailed`: include the full STATUS frontmatter for each topic.

**Exit codes**:
- 0: success.
- 6 (`E_IO`): underlying I/O failure walking `__threads__/`.

**Examples**:

    $ wkas status
    topic                       state            pri    last  stall
    crp-structure-function      active           high   003   1/3
    grant-2026-jst              needs-pi-review  normal 002   0/3
    _errands                    active           low    011   0/3

**See also**: `../../../references/folder-spec.md` §3 (computed-live fields), §5 (stall
counter), `../../../references/cycle-protocol.md` §1.

### `wkas show` — full topic detail

**Audience**: PI

**Synopsis**: `wkas show <topic>`

**Behavior**: Renders the full `STATUS.md` frontmatter, the latest
cycle's outcome and `next_decision`, the list of open questions, and the
last few commits on `topic/<slug>`. Single page; no follow-on commands
needed.

**Flags**: none.

**Exit codes**:
- 0: rendered.
- 4 (`E_NOTFOUND`): topic not found.

**Examples**:

    $ wkas show crp-structure-function

**See also**: `../../../references/folder-spec.md` §3, `../../../references/cycle-protocol.md` §3 (manifest order).

### `wkas next` — predict next wake target

**Audience**: PI

**Synopsis**: `wkas next [--explain]`

**Behavior**: Runs the topic-selection ranking *without* switching
worktree or recording state. Prints the topic the LLM would pick on the
next `wake`. With `--explain`, prints the full ranking inputs (priority,
last-cycle age, auto-flip status) and the per-candidate selection
rationale.

**Flags**:
- `--explain`: print ranking inputs and per-candidate rationale.

**Exit codes**:
- 0: success (or `no_eligible_topic`, which is *not* an error here —
  prints the same envelope `wake` would).

**Examples**:

    $ wkas next --explain
    chosen: crp-structure-function
    rationale: priority=high, last_cycle_age=18h, auto_flips_applied=[IntentRevised]

**See also**: `../../../references/cycle-protocol.md` §2 (Step 0), `../../../references/folder-spec.md` §5
(auto-flip rules).

### `wkas validate` — validate or repair every topic

**Audience**: Shared

**Synopsis**: `wkas validate [--fix --confirm]`

**Behavior**: Walks every `__threads__/<topic>/` and runs the
hook-side invariants — schema, INTENT-write protection, tagged-cycle
staging guard, and the post-hoc cycle immutability digest:

- STATUS frontmatter schema (`status-frontmatter-schema`)
- QUESTIONS format (`questions-malformed`)
- INTENT presence (`intent-missing`)
- required PI files present (`missing-pi-file`)
- cycle-dir immutability digest, post-hoc (`cycle-dir-hash-drift`)
- **NEW**: staged paths under a *tagged* cycle dir at commit time
  (`tagged-cycle-staged`) — finalized cycles are append-only
- **NEW**: INTENT.md staged on a `topic/*` branch
  (`intent-write-on-topic`) — INTENT.md is PI-write-only; mutate via
  `wkas ack` on the PI working branch, or escalate via `wkas ask`

Read-only by default. With `--fix --confirm` performs *narrow*
schema-level repairs: missing `*answer:*` line, drifted `topic` field,
malformed YAML key order. Refuses anything that requires judgement.

The orphan-cycle predicate (`cycle-NNN/` on disk with no
`cycle/<slug>/<NNN>` tag) is **no longer enforced by the hook** — the
hook used to reject every legitimate mid-cycle commit because an open
cycle dir is structurally untagged between `begin-cycle` and
`finish-cycle`. Detection happens at `wkas wake` (one-line advisory)
and at `wkas begin-cycle` (refuse-to-overwrite path); recovery from an
interrupted finalize uses `wkas begin-cycle --resume` or `wkas
abort-cycle`. Branch alignment is also *not* checked here — that
precondition lives in `wkas begin-cycle` (the moment misalignment
matters), so PI commits from the PI working branch no longer trip the pre-commit hook.

**Flags**:
- `--fix`: apply schema-level repairs (requires `--confirm`).
- `--confirm`: acknowledgement gate paired with `--fix`.

**Exit codes**:
- 0: clean (or all repairs applied).
- 1 (`E_VALIDATION`): unrepaired violations remain (no `--fix`, or
  violations outside the repair scope).
- 7 (`E_REFUSED`): `--fix` without `--confirm`.

**Examples**:

    $ wkas validate
    crp-structure-function  OK
    grant-2026-jst          ERR  STATUS.md: 'topic' (grant-2026) does not match folder name
    1 topic with violations; rerun with `wkas repair grant-2026-jst --confirm`

**See also**: `wkas repair` (per-topic), `../../../references/folder-spec.md` §3 (schema).

### `wkas repair` — repair a single topic

**Audience**: PI

**Synopsis**: `wkas repair <topic> [--confirm]`

**Behavior**: Last-resort, per-topic schema repair. Runs the same narrow
fixes as `validate --fix` but scoped to one topic. Dry-run by default —
prints the planned changes. `--confirm` applies them. Must run on the PI
working branch (default `main`; see `wkas.pi.branch`); invoking from a
`topic/<slug>` worktree is refused.

**Flags**:
- `--confirm`: apply the repair (without it, prints the plan and exits 0).

**Exit codes**:
- 0: dry-run printed, or repair applied.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): nothing to repair, violation outside repair scope, or invoked off the PI working branch.

**Examples**:

    $ wkas repair grant-2026-jst
    plan: rewrite STATUS.md 'topic' field grant-2026 → grant-2026-jst
    (re-run with --confirm to apply)

**See also**: `wkas validate`, `../../../references/folder-spec.md` §3.

### `wkas log` — render a cycle's WORKLOG/HANDOFF

**Audience**: Shared

**Synopsis**: `wkas log <topic> [--cycle <N>]`

**Behavior**: Concatenates `cycles/cycle-NNN/HANDOFF.md` and
`cycles/cycle-NNN/WORKLOG.md` for the named cycle (or the latest if
omitted) and renders them inline. Saves the PI from `cd`-ing into the
worktree and the LLM from re-deriving the path.

**Flags**:
- `--cycle <N>`: specific cycle number; default is the latest cycle.

**Exit codes**:
- 0: rendered.
- 4 (`E_NOTFOUND`): topic not found, or cycle number does not exist.

**Examples**:

    $ wkas log crp-structure-function --cycle 2

**See also**: `../../../references/folder-spec.md` §1 (cycle dir layout), `../../../references/cycle-protocol.md`
§3 (manifest order).

### `wkas search-reports` — search `__reports__/`

**Audience**: Shared

**Synopsis**: `wkas search-reports <query> [--topic <slug>] [--type <kind>]`

**Behavior**: Free-text search over `__reports__/<topic>/*.md`. Optional
filters by topic and report type. Prints matching path + line excerpts.
Useful for the PI's "where did we see this before?" query and for the
LLM's wake-up context-gathering.

**Flags**:
- `--topic <slug>`: restrict to a single topic's reports.
- `--type <analysis|issue|test|knowledge>`: restrict by writing-reports
  taxonomy. (The set is a scaffold-time placeholder; the writing-reports
  extension owns the canonical taxonomy.)

**Exit codes**:
- 0: search completed (zero matches still exits 0).
- 4 (`E_NOTFOUND`): named topic does not exist (only when `--topic` given).

**Examples**:

    $ wkas search-reports "disulfide pattern" --topic crp-structure-function
    __reports__/crp-structure-function/r02-architecture.md:14: ...inhibitor-cystine-knot...

**See also**: the `writing-reports` skill, `../../../references/folder-spec.md` §10.

---

## 6. PI signaling

### `wkas ack` — acknowledge a cycle

**Audience**: PI

**Synopsis**: `wkas ack <topic>`

**Behavior**: The minimum-friction "I reviewed, looks good, continue"
signal. On a `needs-pi-review` topic it sets the persisted state to
`pi-reviewed` (FSM edge) and resets the stall counter. `pi-reviewed` is
wake-eligible just like `active`, so the topic is selectable on the next
`wake`; `begin-cycle` then consumes it back to `active` once the LLM picks
it up. The acknowledgement is the STATUS state itself — no marker file is
written, so a topic the PI has reviewed reads `pi-reviewed` rather than
being indistinguishable from one still awaiting review.

On any other accepted state (`active`, `blocked`, `stalled`, or an
already-`pi-reviewed` topic) the state is left unchanged and the counter is
not reset — ack there is purely the commit step below. A second ack on a
`pi-reviewed` topic is an idempotent no-op on state.

If any of `STATUS.md` / `INTENT.md` / `INBOX.md` / `QUESTIONS.md` differs
from `HEAD` (because the PI revised intent or appended to the inbox in the
same edit pass that produced the ack — and, for a `needs-pi-review` topic,
the `→ pi-reviewed` STATUS write itself), `wkas ack` commits those four
files on the PI working branch (default `main`; see `wkas.pi.branch`) with
an auto-generated `pi-ack(<slug>): <summary>` Conventional Commits message.
The commit step is idempotent: multiple back-to-back runs without intervening
edits create at most one commit.

`pi-ack` commits are searchable with `git log --grep='^pi-ack' --oneline`
(see the Commit conventions section above) so the PI's review trail is
discoverable from git history alone. Must run on the PI working branch;
invoking from a `topic/<slug>` worktree is refused.

**Exit codes**:
- 0: acked (and committed if PI files changed).
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic is `paused` or `closed` (use `wkas resume` /
  `wkas reopen` first), or invoked off the PI working branch.

**Examples**:

    $ wkas ack crp-structure-function
    ack topic crp-structure-function: → pi-reviewed; 1 file committed (a1b2c3d)

**See also**: `../../../references/folder-spec.md` §4 (the `pi-reviewed`
state) and §5 (resolution-shaped signals), Commit conventions (above) for
the `pi-ack` type.

### `wkas inbox` — append to INBOX

**Audience**: PI

**Synopsis**: `wkas inbox <topic> --append "<text>" [--re-cycle <N>]`

**Behavior**: Atomic, race-safe append to `INBOX.md`. Equivalent to the
PI editing the file by hand, but safe under concurrent writes. With
`--re-cycle <N>`, the entry is prefixed `re: cycle-NNN` automatically
(so the LLM's auto-flip parser counts it as resolution-shaped). Must
run on the PI working branch (default `main`; see `wkas.pi.branch`);
invoking from a `topic/<slug>` worktree is refused.

**Flags**:
- `--append <text>`: text to append (required).
- `--re-cycle <N>`: reference an earlier cycle when adding context
  retroactively.

**Exit codes**:
- 0: appended.
- 3 (`E_CONFLICT`): two writers raced and the second was rejected.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): invoked off the PI working branch.

**Examples**:

    $ wkas inbox crp-structure-function --append "next cycle: also check oxidation state" --re-cycle 2

**See also**: `../../../references/folder-spec.md` §5, §7 (INBOX format and `re:` tag).

### `wkas questions` — cross-topic question dashboard and in-place answer writer

**Audience**: Shared

**Synopsis**:

    # read mode
    wkas questions
    wkas questions --topic <slug>
    wkas questions --all --answered
    # write mode
    wkas questions --topic <slug> --id <Q-NNN> --answer "<text>" [--overwrite | --append]

**Behavior**: Three modes, selected by flags.

**Digest mode (no flags — the morning-coffee view)**: bare `wkas
questions` renders a per-topic digest. For each topic it shows the
current state, the latest `next_decision` from the most recent
`HANDOFF.md`, and every open question. This is the command to run
when arriving at the terminal to see what the LLM left for you. Hard
questions are rendered unmarked (they gate the cycle); soft questions
carry a `[soft]` tag and do not block.

**Table / filtered mode (any read flag set)**: `--all`, `--topic`,
`--open`, or `--answered` switches to a flat one-row-per-question
table. `--all` includes every topic regardless of state; `--topic
<slug>` restricts to one. `--open` and `--answered` are mutually
exclusive status filters; if neither is set (but another filter is
active), only open questions are shown.

Per-question priority is surfaced in both read modes: `[soft]` prefix
in the human render, `"priority": "soft"|"hard"` field in JSON.
Legacy questions without a recorded priority parse as hard. See `wkas
ask --hard` for the soft/hard semantics.

**Write mode (--answer present)**: `--topic` and `--id` are both
required when `--answer` is passed. The text `"<answer> — PI,
<UTC-date>"` is written atomically into the `*answer:*` block of the
named question. Requires HEAD to be on the PI working branch (default
`main`; see `wkas.pi.branch`) (PI-signaling gate).
By default refuses if the question is already answered; use
`--overwrite` to replace or `--append` to add a follow-up line below
the existing answer. The handler does **not** commit — like `wkas
inbox`, it writes the working-tree file and lets `wkas wake` detect
the filled answer via content-hash.

**Flags**:

Read mode:
- `--all`: show questions for every topic (mutually exclusive with `--topic`).
- `--topic <slug>`: restrict to a single topic.
- `--open`: only open questions (mutually exclusive with `--answered`).
- `--answered`: only answered questions.

Write mode:
- `--topic <slug>`: topic whose QUESTIONS.md to update (required with `--answer`).
- `--id <Q-NNN>`: question ID to answer, e.g. `Q-001` (required with `--answer`).
- `--answer "<text>"`: answer text (auto-signed `— PI, <date>`). Requires `--topic` + `--id`.
- `--overwrite`: replace an existing answer (mutually exclusive with `--append`).
- `--append`: add a signed line below the existing answer (mutually exclusive with `--overwrite`).

**Exit codes**:

Read mode:
- 0: rendered (empty result is still 0).
- 2 (argument parser): invalid flag combination — `--all` + `--topic`, or `--open` + `--answered` — rejected by the argument parser (clap's standard usage-error code, consistent with other `wkas` commands).
- 4 (`E_NOTFOUND`): named topic does not exist.

Write mode:
- 0: answer written successfully.
- 2 (argument parser): invalid flag combination — `--overwrite` + `--append` together, or `--answer` without `--topic`/`--id` — rejected by the argument parser before the handler runs (clap's standard usage-error code).
- 2 (`E_SCHEMA`): QUESTIONS.md is malformed (missing answer line, duplicate ID, …). Run `wkas validate <t>` then `wkas repair <t>`.
- 4 (`E_NOTFOUND`): topic or question ID not found.
- 6 (`E_IO`): I/O failure writing QUESTIONS.md.
- 7 (`E_REFUSED`): question already answered (pass `--overwrite` or `--append`), or HEAD is not on the PI working branch.
- 8 (`E_ARGUMENT`): `--id` not shaped as Q-NNN; or empty `--answer` text — handler-level validation that runs after the argument parser.

**Examples**:

    $ wkas questions
    # crp-structure-function [active]
      next: re-run the binding assay with the corrected buffer
      open questions (2):
        - Q-004 Concentration range for the binding assay?
        - Q-005 Should we widen scope to mutants? [soft]
    # grant-2026-jst [blocked]
      next: wait for PI answer on Q-001
      open questions (1):
        - Q-001 Section 4 budget cap for travel?

    $ wkas questions --topic crp-structure-function --answered
    topic                   id     prompt                                             asked  answer
    crp-structure-function  Q-001  Does the disulfide pattern in CRP-X match…         1     yes — matches inhibitor-cystine-knot.

    $ wkas questions --topic crp-structure-function --id Q-004 \
        --answer "1 nM to 10 µM, log-spaced"
    ✓ questions topic crp-structure-function Q-004: Q-004 answered (open → answered)

    $ wkas questions --topic crp-structure-function --id Q-004 \
        --answer "correction: 0.1 nM lower bound" --append
    ✓ questions topic crp-structure-function Q-004: Q-004 answered (open → answered)

**See also**: `../../../references/folder-spec.md` §6 (QUESTIONS format), `wkas ask --hard`
for the soft/hard priority distinction.

---

## 7. LLM cycle

### `wkas wake` — pick next topic + manifest

**Audience**: LLM

**Synopsis**: `wkas wake [--dry-run]`

**Behavior**: Step 0 of the per-cycle script. Enumerates
`__threads__/<topic>/`, evaluates auto-flip rules against the snapshot
captured at the prior cycle's `begin-cycle`, ranks eligible topics by
priority and last-cycle age, and returns the wake-up manifest: chosen
topic, `topic/<slug>` branch name, resolved absolute paths to read in
the documented order (see `../../../references/cycle-protocol.md` §3), and the list of
auto-flips applied. `wake` does **not** change cwd and does not check
out `topic/<slug>` — the runtime that fires the cycle agent is what
provisions a worktree on that branch (see `../../../references/git-discipline.md` §2). With
`--dry-run`, prints the selection without recording state.

`wake` also prints a one-line **orphan-cycle advisory** for every
topic whose latest on-disk `cycle-NNN/` has no `cycle/<slug>/<NNN>`
tag (an interrupted `finish-cycle`); recover with `wkas begin-cycle
--resume` or `wkas abort-cycle`. This advisory replaces the
pre-commit hook's old orphan-cycle rejection, which used to block
every legitimate mid-cycle commit.

**Flags**:
- `--dry-run`: print the selection without committing to it.

**Exit codes**:
- 0: a topic was chosen (output payload includes the manifest), OR no
  topic was eligible (output payload is `no_eligible_topic`). Both are
  legal terminal states — the LLM exits cleanly on the latter.
- 6 (`E_IO`): underlying I/O failure walking `__threads__/` or reading
  snapshot refs.

**Examples**:

    $ wkas wake
    → wake selected topic: crp-structure-function
      branch: topic/crp-structure-function

    manifest (read in order)
      1: __threads__/crp-structure-function/STATUS.md
      ...

    auto-flips applied
      - crp-structure-function: needs-pi-review → active (signal=IntentRevised)

**See also**: `../../../references/cycle-protocol.md` §2 (Step 0), `../../../references/folder-spec.md` §5
(auto-flip rules), `../../../references/git-discipline.md` §5 (snapshot refs).

### `wkas diff` — diff PI edits across cycles

**Audience**: LLM

**Synopsis**: `wkas diff <topic> [--from <N>] [--to <N>]`

**Behavior**: Diffs `INTENT.md`, `INBOX.md`, `QUESTIONS.md`, `STATUS.md`
between two cycle snapshots. Default range is `cycle-(N-1)` to current
working tree. The LLM uses this in step 1 of the cycle script to
distinguish PI revisions from sync-driven mtime churn (snapshot refs are
content-hashed, not mtime-based).

**Flags**:
- `--from <N>`: lower-bound cycle number (inclusive).
- `--to <N>`: upper-bound cycle number (inclusive).

**Exit codes**:
- 0: diff rendered (empty diff still exits 0).
- 4 (`E_NOTFOUND`): topic not found, or cycle range names a snapshot
  that does not exist.

**Examples**:

    $ wkas diff crp-structure-function --from 2

**See also**: `../../../references/cycle-protocol.md` §3 (manifest item 9), `../../../references/git-discipline.md`
§5 (snapshot ref namespace).

### `wkas begin-cycle` — open a new cycle

**Audience**: LLM

**Synopsis**: `wkas begin-cycle <topic> [--resume] [--abort-prior]`

**Behavior**: Step 2 of the cycle script. Verifies HEAD is on
`topic/<slug>` before any state mutation (precondition relocated from
the former `wkas validate` branch-alignment check) and refuses with a
clear diagnostic naming the actual and expected branch on mismatch.
Then runs the cycle-boundary sync: merges the PI working branch into
`topic/<slug>` via the shared `--no-ff` helper (`git_ops::merge_no_ff`)
with the fast-forward path enabled, so PI activity that landed on the PI
working branch since the last cycle is visible to the worker as soon as
the cycle opens. Fast-forwards and merge commits emit a one-line stderr
advisory; a no-op (PI working branch unchanged) continues silently; a true content conflict
refuses with `E_CONFLICT` and a diagnostic naming the offending paths
plus the recovery hint to resolve manually then re-run. Auto-checks
the open-Q hard-block (refuses to start if any Q has an empty
`*answer:*` block); captures the live PI files into
`refs/wkas/snapshots/<topic>/<NNN>`; creates `cycles/cycle-NNN/`;
records the cycle's start. If the topic was `pi-reviewed` (the PI ran
`wkas ack`), begin-cycle consumes that input and flips the state back to
`active` — the snapshot baseline records the `pi-reviewed` STATUS, and the
flip to `active` rides the cycle's own commits. If a prior cycle dir exists without a tag
(orphan from a crash), refuses unless `--resume` (continue writing
into it) or `--abort-prior` (delete and start fresh) is passed.

**Flags**:
- `--resume`: resume a partially-written prior cycle instead of starting fresh.
- `--abort-prior`: discard the prior cycle dir before starting (crash recovery).

**Exit codes**:
- 0: cycle opened.
- 3 (`E_CONFLICT`): the cycle-boundary PI-working-branch-into-topic sync
  produced a content conflict the helper could not auto-resolve. Diagnostic
  on stderr names the offending paths; resolve manually on `topic/<slug>`
  then re-run `wkas begin-cycle`.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): hard-block fired (open Q exists), or HEAD is not on
  `topic/<slug>` (run `git checkout topic/<slug>` from the project
  root, or invoke from inside the runtime-spawned worktree of
  `topic/<slug>`), or orphan cycle detected without
  `--resume`/`--abort-prior`, or topic state is ineligible.

**Examples**:

    $ wkas begin-cycle crp-structure-function
    cycle-003 opened (snapshot: refs/wkas/snapshots/crp-structure-function/003)

**See also**: `../../../references/cycle-protocol.md` §4 (Step 2), `../../../references/folder-spec.md` §6
(open-Q hard-block), `../../../references/git-discipline.md` §5 (snapshot ref).

### `wkas finish-cycle` — finish a cycle atomically

**Audience**: LLM

**Synopsis**:

    wkas finish-cycle <topic> \
      --outcome <open|proposed-resolution|blocked-on-questions|escalated> \
      --next-decision "<text>" \
      --artifacts <path,path,...> \
      --roadmap-refs <ref,ref,...> \
      --worklog <path> \
      [--escalation-reason "<text>"] \
      [--no-tag]

**Behavior**: Step 5 of the cycle script. Performs, in one atomic
transaction: **L3 honesty-contract gate** (refuses on any untraced,
non-gitignored file in the working tree — see Exit codes below); drift
check (content-hash of PI files against the snapshot captured at
`begin-cycle`); writes `cycles/cycle-NNN/{HANDOFF, WORKLOG,
ARTIFACTS}.md`; updates `STATUS.md` per the cadence policy
(`per-cycle` → `needs-pi-review`, `on-milestones` → stay `active`);
optionally updates `__roadmap__/` via the `dirtree-rdm` integration;
emits the boundary commit `chore(<slug>): close cycle-NNN`; tags
`cycle/<slug>/NNN`; merges topic back to the PI working branch (default
`main`; see `wkas.pi.branch`) via the shared `--no-ff` helper
(`git_ops::merge_no_ff` with the fast-forward path disabled) so every
closed cycle — regardless of outcome (`open`, `proposed-resolution`,
`blocked-on-questions`, `escalated`) — folds into the PI working branch
as one inspectable merge commit. The LLM does not stage
the boundary commit by hand — but it MUST commit its own intra-cycle
work before invoking this command (the L3 gate refuses otherwise).
The agent must also dispatch the verifier sub-agent (per
`../../../references/verifier-mandate.md`) before invoking.

**Re-run semantic** (conflict recovery). When the topic-to-PI-working-branch
merge-back step refuses on a content conflict the helper cannot
auto-resolve, the close commit + cycle tag remain on
`topic/<slug>` but the PI working branch is untouched. After the PI resolves
the conflict on the PI working branch (typically by a manual merge of
`topic/<slug>` with hand-picked content), re-running `wkas finish-cycle`
with the same arguments detects the prior close commit + tag and skips the
L3 gate, the close commit, the tag — jumping straight to the merge-back
retry. The cycle tag pointer is never re-stamped.

**Flags**:
- `--outcome <…>`: required; one of `open`, `proposed-resolution`,
  `blocked-on-questions`, `escalated`.
- `--next-decision <text>`: concise next-cycle decision pointer for HANDOFF.
- `--artifacts <path,…>`: comma-separated artifact paths. **Pointer-only.**
  The paths are recorded in `ARTIFACTS.md` as the cycle's report-pointer
  list; the close commit does NOT auto-stage them. The agent committed
  them earlier (the L3 gate forced it).
- `--roadmap-refs <ref,…>`: comma-separated `__roadmap__/` leaf paths
  `dirtree-rdm` is asked to update. **Auto-staged.** `dirtree-rdm`
  mutates these files inside finish-cycle (after the L3 gate fires),
  so the close commit stages each ref plus every `README.md` from the
  ref's directory up to `__roadmap__/<topic>/`. Refs outside
  `__roadmap__/<slug>/` are recorded but not staged (stderr warning).
- `--worklog <path>`: path to the WORKLOG file authored during the cycle.
- `--escalation-reason <text>`: required when `--outcome escalated`; rejected otherwise.
- `--no-tag`: skip the `cycle/<topic>/NNN` tag (rare; for crash recovery only).

**Exit codes**:
- 0: cycle finalized; tag pushed (unless `--no-tag`); merge-back to
  the PI working branch committed (or was a no-op when the PI working
  branch already saw the cycle).
- 3 (`E_CONFLICT`): the boundary commit raced another writer, OR the
  cycle-boundary topic-back-to-PI-working-branch merge-back refused on a
  content conflict. In the latter case the close commit + cycle tag remain
  on `topic/<slug>` and the PI working branch is untouched; the diagnostic
  names the offending paths and instructs the PI to resolve on the PI
  working branch manually then re-run `wkas finish-cycle` to complete the
  merge — re-run safety skips the L3 gate / close commit / tag steps when
  both the close commit AND tag for cycle-NNN are already present.
- 4 (`E_NOTFOUND`): topic / cycle / worklog file not found.
- 5 (`E_CONCURRENT`): drift detected — a PI file's content hash changed
  versus the `begin-cycle` snapshot. The LLM should re-read the PI
  channel (`wkas diff`) and either fold the change in or exit with a
  remediation note.
- 7 (`E_REFUSED`): outcome inconsistent with state (e.g.
  `--outcome escalated` without `--escalation-reason`; pre-commit hook
  refused), OR the L3 honesty-contract gate refused on untraced
  working-tree state. Diagnostic on stderr names up to 10 offending
  paths; only gitignored paths are exempt.
- 8 (`E_ARGUMENT`): unknown outcome value or malformed flag set.

**Examples**:

    $ wkas finish-cycle crp-structure-function \
        --outcome open \
        --next-decision "scan literature for canonical knot variants" \
        --artifacts __reports__/crp-structure-function/r03-knowledge.md \
        --roadmap-refs crp-survey/L02 \
        --worklog /tmp/worklog-cycle-003.md
    cycle-003 closed; tag cycle/crp-structure-function/003 pushed; STATUS → needs-pi-review

**See also**: `../../../references/cycle-protocol.md` §7 (Step 5), `../../../references/honesty-contract.md`
§4 (outcome discipline) and §5 (escalation triggers),
`../../../references/verifier-mandate.md` (verifier dispatched before this call),
`../../../references/git-discipline.md` §4 (boundary commit + tag).

### `wkas abort-cycle` — discard a partially-written cycle

**Audience**: LLM

**Synopsis**: `wkas abort-cycle <topic>`

**Behavior**: Crash-recovery escape hatch. Removes
`cycles/cycle-NNN/` and the snapshot ref
`refs/wkas/snapshots/<topic>/<NNN>` for the most recent unsealed cycle.
Refuses if the cycle is already tagged (immutability is preserved). The
next `begin-cycle` will reuse the same NNN.

**Flags**: none.

**Exit codes**:
- 0: aborted.
- 4 (`E_NOTFOUND`): topic not found, or no unsealed cycle exists.
- 7 (`E_REFUSED`): the cycle is already tagged
  (`cycle/<topic>/NNN` exists) — refuse rather than violate immutability.

**Examples**:

    $ wkas abort-cycle crp-structure-function
    aborted cycle-003 (snapshot ref deleted; next begin-cycle will reuse 003)

**See also**: `../../../references/git-discipline.md` §4 (immutability), `../../../references/cycle-protocol.md` §4.

---

## 8. LLM signaling

### `wkas ask` — ask a question

**Audience**: LLM

**Synopsis**: `wkas ask <topic> "<question>" [--hard]`

**Behavior**: Atomic append to `QUESTIONS.md` with an auto-incremented
`Q-NNN` ID. Writes the `*asked: cycle-NNN*` line, a
`*priority: <soft|hard>*` line, and an empty `*answer:*` block per the
schema. The LLM never hand-edits `QUESTIONS.md` — that makes the
auto-increment race-prone and breaks the open-iff-empty detector.

**Default is soft**. Without flags, `wkas ask` records the question
with `*priority: soft*`: the question is logged for PI review without
halting the cycle. The topic stays `active`, surfacing the open
question in `wkas questions` while the LLM continues
producing the work it can complete without the answer. Use this shape
when the question is steering — "I'd like guidance, but I have
non-blocking work to do meanwhile."

**`--hard` opts back into the legacy blocking semantic**. With
`--hard` the question is recorded with `*priority: hard*` and the next
`wkas wake` observes the topic as `blocked` (`active → blocked`
auto-flip). Use this when the cycle genuinely cannot proceed without
the answer — the same situation `--outcome blocked-on-questions`
covers at end-of-cycle.

The state mutation is **deliberately lazy**, not an oversight. Both
edges of `active ⇄ blocked` are derivation-based (computed at wake from
`count_open_hard_questions`), so the FSM stays symmetric: there is no
PI verb that says "unblock" — `blocked → active` falls out of every
hard Q being answered — and forcing the forward edge to be eager would
make the model harder to reason about. `wkas ask` writes content;
`wkas wake` observes it. STATUS.md's `state` field is a cached
projection of `QUESTIONS.md` ground truth, refreshed on every wake.

The wake-time auto-flip predicate counts only **hard** open questions:
soft open questions never gate `active → blocked` and never gate the
`blocked → active` unblock. A topic with one hard + one soft open Q
flips back to `active` the moment the hard one is answered, leaving
the soft Q open for continued discussion.

**Backward compatibility**. A `QUESTIONS.md` authored before the
priority field existed is parsed as all-hard, so the original blocking
semantic is preserved verbatim on upgrade. Unknown `*priority:*`
labels fall back to `hard` so a typo cannot silently demote a blocking
question.

**Flags**:
- `--hard`: mark the question cycle-blocking (`*priority: hard*`).
  Without this flag the question is recorded as soft.

**Exit codes**:
- 0: question recorded.
- 3 (`E_CONFLICT`): two writers raced and the second was rejected.
- 4 (`E_NOTFOUND`): topic not found.

**Examples**:

    $ wkas ask crp-structure-function "Concentration range for the binding assay?"
    ✓ ask: Q-004 (soft) appended to topic `crp-structure-function`.

    $ wkas ask crp-structure-function "Is the disulfide pattern even correct?" --hard
    ✓ ask: Q-005 (hard) appended to topic `crp-structure-function`.

**See also**: `../../../references/folder-spec.md` §6 (QUESTIONS format), `../../../references/cycle-protocol.md`
§5 (decide-step usage), `../../../references/honesty-contract.md` §6 (operational test for
soft vs hard).

### `wkas inbox-ack` — acknowledge consumed INBOX items

**Audience**: LLM

**Synopsis**:

    wkas inbox-ack <topic> --items <id> <id> [<id> ...]
    wkas inbox-ack <topic> --items <id>,<id>[,<id>,...]

**Behavior**: Two-phase atomic clear: the LLM names the items it
consumed (and explains how it filed each in `WORKLOG.md`); the CLI
removes those items from `INBOX.md` in a single transaction. The PI sees
in the next cycle's `WORKLOG.md` exactly which items were consumed and
how, before they are cleared from the file.

`--items` accepts either space-separated values (the LLM-friendly
shape — agents naturally reach for `--items id1 id2 id3`) or a single
comma-separated value (the legacy shape). Both produce the same id
list. Keep all ids on one shell line; the multi-line backslash-newline
shape breaks because the leading whitespace becomes part of the next
argv slot.

**Flags**:
- `--items <id>...`: INBOX item IDs to clear. Accepts space-separated
  values or a single comma-separated value.

**Exit codes**:
- 0: items cleared.
- 3 (`E_CONFLICT`): an item ID matched an entry that was modified after
  the cycle began.
- 4 (`E_NOTFOUND`): topic not found, or one of the named item IDs does
  not exist in `INBOX.md`.

**Examples**:

    $ wkas inbox-ack crp-structure-function --items i3 i4
    $ wkas inbox-ack crp-structure-function --items i3,i4

**See also**: `../../../references/folder-spec.md` §7 (INBOX two-phase ack model),
`../../../references/cycle-protocol.md` §5 (decide step).

---

## See also

- `../../../references/folder-spec.md` — the substrate schema this CLI enforces (STATUS,
  FSM, file roles, auto-flip rules, QUESTIONS / INBOX formats)
- `../../../references/cycle-protocol.md` — the per-cycle 6-step script that wraps `wake`,
  `diff`, `begin-cycle`, `finish-cycle`
- `../../../references/git-discipline.md` — branch/worktree/tag mechanics behind `init`,
  `close`, `finish-cycle`, `begin-cycle` (snapshot refs)
- `../../../references/honesty-contract.md` — outcome discipline driving `--outcome` and
  `--escalation-reason` on `finish-cycle`
- `../../../references/verifier-mandate.md` — the verifier sub-agent the LLM dispatches
  before `finish-cycle`
