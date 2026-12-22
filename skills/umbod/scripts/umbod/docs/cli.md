# umbod CLI

Full command reference for the `umbod` binary — the umbod runtime that
algorithmically enforces the topic FSM, folder protocol, and cycle invariants
so the LLM does not have to internalize them. For the substrate schema see
`../../../references/folder-spec.md`; for the per-cycle script see `../../../references/cycle-protocol.md`; for the
branching/tag conventions see `../../../references/git-discipline.md`; for the outcome discipline
that drives `finish-cycle` see `../../../references/honesty-contract.md`; for the verifier
sub-agent referenced under `finish-cycle` see `../../../references/verifier-mandate.md`.

The surface is grouped into six audience buckets, visible in `umbod --help`
via clap `next_help_heading`:

- **PI lifecycle** — topic creation, pause/resume, close/reopen, priority
- **PI read** — dashboards and inspection commands, including `next`
  (Shared) — the read-only topic-selection step that opens every LLM cycle
- **PI signaling** — review acknowledgement, inbox append, and the
  question dashboard/mutation verbs (`questions` read-only, `answer` write)
- **LLM cycle** — `next` (selection, §5) → diff → begin-cycle →
  finish-cycle → abort-cycle
- **LLM signaling** — ask, inbox-ack
- **Projects** — `project` (cross-project registry CRUD) and `discover`
  (batch-register scan results into that same registry); these two act on
  `~/.config/umbod/projects.toml`, not on any single project's
  `__threads__/`, so neither consults `--directory`/`--project` (§2, §9)

**Shared** is a tag, not a seventh bucket. Several commands are intended to be
useful from either side (`validate`, `log`, `search-reports`, `questions`,
`status`, `show`, `project`, `discover`); each is listed under its primary
clap heading and marked `Shared` in the quick-reference table below.

## PI working branch (`umbod.pi.branch`)

The branch that `umbod` treats as the PI's canonical checkout is configurable
per repo via the git config key `umbod.pi.branch` (default: `main`). Set it
with `git config umbod.pi.branch dev` to switch a repo whose integration
branch is `dev` rather than `main`. This mirrors the `umbod.agent.*`
per-repo pattern for agent identity. The setting governs:

- **PI HEAD gate**: `ack`, `inbox`, `pause`, `resume`, `reopen`, `close`,
  `priority`, and `answer` all require HEAD to be on the PI
  working branch; invoking from a `topic/<slug>` worktree is refused.
  `umbod questions` is read-only and carries no such gate — it may be run
  from either branch.
- **`umbod init`**: scaffolds the topic files on the PI working branch and
  cuts `topic/<slug>` from it.
- **Cycle-boundary merges**: `begin-cycle` syncs `<pi-branch> → topic/<slug>`;
  `finish-cycle` merges `topic/<slug> → <pi-branch>` and, as its final step,
  checks the PI working branch back out (best-effort).

## Contents

- 1. Quick reference
- 2. Global flags
- 3. Exit codes
- 4. PI lifecycle (`init`, `pause`, `resume`, `reopen`, `close`, `priority`)
- 5. PI read (`status`, `show`, `next`, `validate`, `log`, `search-reports`)
- 6. PI signaling (`ack`, `inbox`, `questions`, `answer`)
- 7. LLM cycle (`diff`, `begin-cycle`, `finish-cycle`, `abort-cycle`) —
  preceded by `next` (§5), the selection step
- 8. LLM signaling (`ask`, `inbox-ack`)
- 9. Projects (`list`, `project`, `discover`)

## 1. Quick reference

Twenty-six commands. The audience tag is the *primary* caller; commands
tagged Shared are intended to be useful to both.

| Command | Audience | Purpose |
|---|---|---|
| `init` | PI | Scaffold a new topic dir on the PI working branch (default `main`) and cut `topic/<slug>`. |
| `pause` | PI | Park an active topic so it is excluded from topic selection (`umbod next`). |
| `resume` | PI | Re-enter from `paused` or `stalled`. |
| `reopen` | PI | Re-enter a `closed` topic (requires `--confirm`). |
| `close` | PI | Mark a topic done (state change only — no merge, no branch deletion). |
| `priority` | PI | Set `priority: high|normal|low` in STATUS. |
| `doctor` | Shared | Diagnose the install, its update status and environment sanity. |
| `status` | PI | Per-topic dashboard of one project ("morning-coffee command"; zoom in: `show <topic>`). |
| `show` | PI | Full STATUS, latest cycle outcome, open Qs, recent commits — the innermost rung of `list` → `status` → `show`. |
| `next` | Shared | Read-only topic-selection step; names the topic the LLM should pass to `begin-cycle`. |
| `validate` | Shared | Validate every topic (read-only; exit 1 on violations). |
| `log` | Shared | Render a cycle's WORKLOG/HANDOFF without filesystem dives. |
| `search-reports` | Shared | Free-text search over `__reports__/`, with filters. |
| `ack` | PI | "Reviewed, looks good" — sets `needs-pi-review → pi-reviewed`; consumed to `active` at next `begin-cycle`. |
| `inbox` | PI | Add, edit, or remove an entry in a topic's `INBOX.md`. |
| `questions` | Shared | Cross-topic question dashboard, read-only, filterable (`-t/-i/-s/--show`). |
| `answer` | PI | Answer, replace, dismiss, or clear a question. |
| `diff` | LLM | Diff PI edits to INTENT/INBOX/QUESTIONS/STATUS across cycles. |
| `begin-cycle` | LLM | Open a new cycle (folds hard-block check + dir creation + manifest print). |
| `finish-cycle` | LLM | Atomic end-of-turn artifact write + STATUS update + tag. |
| `abort-cycle` | LLM | Discard a partially-written cycle dir before tagging. |
| `ask` | LLM | Create, revise, or withdraw a `QUESTIONS.md` entry (auto-incremented Q-NNN on create). |
| `inbox-ack` | LLM | Acknowledge consumed INBOX items; CLI clears them atomically. |
| `list` | Shared | Cross-project dashboard: health + needs-you per registered project (zoom in: `status`, then `show`). |
| `project` | Shared | Manage the cross-project registry (`~/.config/umbod/projects.toml`): list, show, add, remove, rename, reassign. |
| `discover` | Shared | Scan a directory for candidate project roots and batch-register them into the registry. |

## 2. Global flags

The top-level `Cli` parser carries global flags that apply to every
subcommand:

- `--no-color` — disable ANSI color even when the terminal supports it.
  Applies to read commands; mutating commands always print a one-line
  summary regardless.
- `--json` — switch the read commands' formatted summaries to
  machine-readable JSON. Mutating commands also emit a JSON envelope when
  this is set, but the success/failure shape is the same regardless.
- `-F, --format <human|json|llm>` — select the output mode explicitly.
  `--json` is a back-compat alias for `--format json` and wins when both
  are given; `human` is the default.
- `-C, --directory <path>` — root directory to operate on. Defaults to `.`
  (the current working directory) when omitted, matching every
  pre-Project-API invocation byte-for-byte. A relative `path` is joined
  onto the current working directory; an absolute `path` is used as-is.
  Overridden by `--project` when both are given. Resolved exactly once
  per invocation, for every subcommand **except** `umbod project` and
  `umbod discover` (§9) — those two act on the cross-project registry
  itself, under `~/.config/umbod`, not on a project root, and never
  consult this flag at all.
- `-p, --project <name>` — operate on a project registered under `name` in
  the cross-project registry (`~/.config/umbod/projects.toml`; see §9's
  `umbod project`) instead of the current directory. Looks up `name`'s
  registered path and uses it as the root; overrides `--directory` when
  both are given. An unknown `name` errors, listing every currently
  registered name (`E_NOTFOUND`, exit 4). Like `--directory`, this is
  never consulted by `umbod project` / `umbod discover` (§9).
- `--version` — print the binary version and exit (clap built-in,
  propagated to subcommands).
- `--help` / `-h` — print the audience-grouped help.

`--directory`/`--project` resolution is skipped entirely for `umbod
project` and `umbod discover` — those two act on the cross-project
registry, not a project root, and so never reach either check below (see
the `--directory` bullet above). Every other subcommand, `umbod init`
and `umbod doctor` included, resolves a root and validates it fail-fast
in two separate stages — but the two stages carve out `init`/`doctor`
differently, so neither is exempt from both:

1. The resolved root must exist as a directory. **No exemptions**: this
   applies to `init` and `doctor` too (a fresh project's *parent*
   directory must already be real, even though its `__threads__/` does
   not exist yet) — a missing or non-directory root fails with
   `E_NOTFOUND` (exit 4).
2. The resolved root must already be a genuine umbod project — i.e.
   contain a `__threads__/` subdirectory — or the command fails with
   `E_ARGUMENT` (exit 8), naming the path and suggesting `umbod init`
   there first. `init` and `doctor` are exempt from this second check
   only: `init` is the command that creates `__threads__/` in a fresh
   project, and `doctor`'s own contract never depended on it existing.

> **`--force-hook` is not a global CLI flag.** It is a library-API
> parameter on the in-process handlers (used to override the pre-commit
> hook check during tests and bootstrap). The current binary does not
> surface it on the command line; if you need it you call into the
> library or set the documented environment escape hatch from the test
> harness. Treat it as future work for the CLI surface.

## 3. Exit codes

The taxonomy lives in `src/ux/error.rs` (`UmbodError`). Every error variant
carries a stable string code (e.g. `E_SCHEMA`) and an exit code in
`1..=15`. Scripts may branch on either; the codes are part of the public
contract and will not be silently renamed.

| Exit | Stable code | Variant | Typical cause |
|------|-------------|---------|---------------|
| 0 | — | — | Success. |
| 1 | `E_VALIDATION` | `ValidationFailed` | `umbod validate` reported at least one violation. |
| 2 | `E_SCHEMA` | `SchemaInvalid` | STATUS / INTENT / HANDOFF frontmatter failed schema validation. |
| 3 | `E_CONFLICT` | `Conflict` | A libgit2 ref-update or cycle-boundary merge raced (`begin-cycle`, `finish-cycle`), or a project name already exists. Not INBOX/QUESTIONS: those take a blocking `flock`, so a racing writer waits rather than being rejected. |
| 4 | `E_NOTFOUND` | `NotFound` | Topic / cycle / file the caller named does not exist. |
| 5 | `E_CONCURRENT` | `ConcurrentEdit` | **Currently unreachable** — no command constructs this variant. Reserved for PI/LLM lock-window collisions; `finish-cycle`'s drift gate, its only former producer, was removed by design. |
| 6 | `E_IO` | `IoError` | Underlying I/O failure (read, write, fsync, lock acquire). |
| 7 | `E_REFUSED` | `Refused` | Handler refused on policy grounds (FSM-illegal transition, missing `--confirm`, dirty worktree, …). |
| 8 | `E_ARGUMENT` | `InvalidArgument` | Slug failed regex, numeric flag out of range, mutually-exclusive flags both set. |
| 15 | `E_INTERNAL` | `Internal` | Catch-all for unexpected failures. |

Two codes are not repeated in the per-command tables below, because they are
reachable almost everywhere rather than being specific to one verb:

- **`E_SCHEMA` (2)** is returned by any command that reads a topic's frontmatter
  when that file is malformed — every lifecycle verb, and the read and cycle
  commands. `umbod validate` is the deliberate exception: it treats malformed
  frontmatter as a *reportable violation* rather than a read failure and exits 1.
- **`E_INTERNAL` (15)** is the catch-all for unexpected failures anywhere.

**Exit 2 is shared, and the two senses are not distinguishable from the code
alone.** A malformed on-disk file yields `E_SCHEMA` (2) through the taxonomy, but a
CLI *usage* error — an unknown flag, a bad enum value — also exits 2, via clap's own
path, before any handler runs and without an `error[<code>]:` line. Scripts that need
to tell them apart must look for that prefix on stderr, not just the status.

The format on stderr is always `umbod: error[<code>]: <message>`. With
`--json`, the same information is emitted as the
`crate::ux::json::ErrEnvelope` shape.

### Commit authorship

`umbod` writes commits on behalf of two distinct roles — the human PI and
the LLM agent — and each commit is attributed to the role of the command
that produced it.

#### Role-to-identity model

| Role | Commands | Identity source |
|------|----------|-----------------|
| **PI** | `init`, `pause`, `resume`, `reopen`, `close`, `priority`, `ack` (7) | `--author` → git `user.name`/`user.email` → synthetic `umbod <umbod@invalid.local>` |
| **LLM agent** | `begin-cycle`, `finish-cycle`, `inbox-ack` (3) | `--author` → git `umbod.agent.name`/`umbod.agent.email` → synthetic `umbod <umbod@invalid.local>` |

The agent resolution chain **never falls back to `user.*`**: an unconfigured
agent degrades to the neutral `umbod` identity rather than being
misattributed to the human PI.

The cycle-boundary `--no-ff` merges (from `begin-cycle` and `finish-cycle`)
and the hidden `refs/umbod/*` snapshot commits carry the agent identity,
since they are produced by LLM cycle commands.

#### Resolution precedence

Both roles share the same three-tier precedence chain:

1. **`--author "Name <email>"`** (command-line override, highest precedence) —
   parsed from the git-standard `"A U Thor <author@example.com>"` form.
   Returns `E_ARGUMENT` (exit 8) when the string is malformed.
2. **Role-specific git config** — PI resolves `user.name`/`user.email`;
   the agent resolves `umbod.agent.name`/`umbod.agent.email`. Both-or-nothing:
   a half-configured pair is treated as unset and resolution falls through.
3. **Synthetic fallback** — `umbod <umbod@invalid.local>` so commits never
   fail on an unconfigured repo (test repos carry no identity by default).

#### Setting the agent identity

```bash
git config --local umbod.agent.name  "Claude Opus 4.5"
git config --local umbod.agent.email "noreply@anthropic.com"
```

Use `--local` so the config is scoped to the repo and persists across
sessions. Endpoints other than Anthropic/Claude should supply their own
`umbod.agent.email`.

#### The `--author` flag

All 10 committing commands accept `-A, --author "Name <email>"` as a
command-line override with highest precedence:

- PI commands: `init`, `pause`, `resume`, `reopen`, `close`, `priority`, `ack`
- LLM commands: `begin-cycle`, `finish-cycle`, `inbox-ack`

#### Commit message shapes

Every message follows Conventional Commits and the `committing-changes`
skill's WHY-focused-body rule. The commit types `umbod` itself emits are:

| Type | Emitted by | Shape |
|------|------------|-------|
| `feat` | `umbod init` | `feat(<slug>): scaffold topic` (the four files appear on `main`) |
| `pi-ack` | `umbod ack` | `pi-ack(<slug>): <summary>` when STATUS/INTENT/INBOX/QUESTIONS differ from HEAD; otherwise no commit |
| `chore` | `umbod finish-cycle` | `chore(<slug>): close cycle-NNN` (the boundary commit; paired with the `cycle/<slug>/NNN` tag — see `../../../references/git-discipline.md` §4) |

PI acknowledgements are searchable by their type prefix:

```bash
git log --grep='^pi-ack' --oneline
```

Mid-cycle commits emitted by the LLM agent (multiple per cycle, per
`../../../references/git-discipline.md` §3) are governed by the `committing-changes` skill
directly and use whatever Conventional Commits type fits the change
(`feat` / `fix` / `docs` / `refactor` / …).

> **Note on the design plan's older mapping.** Earlier drafts of the plan
> reserved exit 2 for "no eligible topic" (the topic-selection step,
> then called `wake`, now `umbod next`) and exit 3/4 for specific
> `finish-cycle` / `begin-cycle` failures. The implementation
> consolidated those into the categorical taxonomy above:
> `umbod next` returning no eligible topic exits 0 with an explicit
> `no_eligible_topic` payload (it is not a failure); `begin-cycle`
> open-cycle-without-flag fires `E_REFUSED` (7). Branch on the stable code, not the exact
> integer, to insulate against future re-numbering inside the reserved
> band.

---

## 4. PI lifecycle

### `umbod init` — scaffold a new topic

**Audience**: PI

**Synopsis**: `umbod init <topic-slug>`

**Behavior**: Scaffolds the four PI files (`STATUS.md`, `INTENT.md`,
`INBOX.md`, `QUESTIONS.md`) into `<project>/__threads__/<slug>/` on
the PI working branch (default `main`; see `umbod.pi.branch`), alongside
an empty `cycles/` directory; commits them on the PI working branch with
`feat(<slug>): scaffold topic`; creates `topic/<slug>` from the PI
working branch HEAD; on first project use installs the pre-commit hook
and pins the snapshot ref namespace via
`gc.reflogExpireUnreachable.refs/umbod/snapshots = never`. The slug must
be kebab-case and unique under `__threads__/`.

The scaffolded `STATUS.md` starts in `state: needs-pi-review`, not
`active` — a freshly-created topic is **not** surfaced by `umbod next`
until the PI acts. This is the onboarding gate, and it has exactly one
way through: the PI must run `umbod ack` (`needs-pi-review →
pi-reviewed`, selection-eligible and consumed back to `active` at the
topic's first `begin-cycle`). There is no file-signal
auto-reactivation — editing `INTENT.md`/`INBOX.md` alone does **not**
make a `needs-pi-review` topic selectable again; only an explicit
`umbod ack` does (see `../../../references/folder-spec.md` §4, §5).

`umbod init` does **not** check out `topic/<slug>`. The checkout happens
at cycle open via `umbod begin-cycle` (see `../../../references/git-discipline.md` §2). On the PI
working branch, the four files are visible to the PI directly; on
`topic/<slug>` they are inherited from the scaffold commit.

**Flags**:
- `-A, --author "Name <email>"`: override the commit author (default: git `user.*`). See "Commit authorship" above.

(`force_hook` exists as a library-API parameter on the in-process handler for test/bootstrap callers; it is not
a flag on the current `umbod init` command line.)

**Exit codes**:
- 0: topic created.
- 4 (`E_NOTFOUND`): repo root not located.
- 7 (`E_REFUSED`): slug already exists.
- 8 (`E_ARGUMENT`): slug failed the kebab-case regex.

**Examples**:

    $ umbod init crp-structure-function
    ▏ initialized topic crp-structure-function: branch topic/crp-structure-function, INTENT.md at __threads__/crp-structure-function/INTENT.md

**See also**: `../../../references/folder-spec.md` §1 (layout), `../../../references/git-discipline.md` §1
(branch creation) and §2 (worktree ownership).

### `umbod pause` — park an active topic

**Audience**: PI

**Synopsis**: `umbod pause <topic>`

**Behavior**: Sets `state: paused` in `STATUS.md`. The next `umbod next`
selection will skip the topic entirely. PI intent only — no cycle-time effects on
the substrate. Must run on the PI working branch (default `main`; see
`umbod.pi.branch`); invoking from a `topic/<slug>` worktree is refused.

**Flags**: none.

**Exit codes**:
- 0: paused.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic is `closed` (use `umbod reopen --confirm` first), or invoked off the PI working branch.

**Examples**:

    $ umbod pause crp-structure-function
    ▏ paused topic crp-structure-function: pi-reviewed → paused

**See also**: `../../../references/folder-spec.md` §4 (FSM).

### `umbod resume` — re-enter from paused or stalled

**Audience**: PI

**Synopsis**: `umbod resume <topic>`

**Behavior**: Flips `state: paused → active` or `state: stalled → active`.
This is the *only* exit from `stalled` — there is no automatic exit
from stalled, by design (the deferred-decision brake; see `../../../references/folder-spec.md` §5).
Resets the per-topic stall counter. Must run on the PI working branch
(default `main`; see `umbod.pi.branch`); invoking from a `topic/<slug>`
worktree is refused.

**Flags**: none.

**Exit codes**:
- 0: resumed.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): topic is not in `paused` or `stalled` (would be a no-op), or invoked off the PI working branch.

**Examples**:

    $ umbod resume crp-structure-function
    ▏ resumed topic crp-structure-function: paused → active

**See also**: `../../../references/folder-spec.md` §4 (FSM), §5 (stall counter mechanics).

### `umbod reopen` — re-enter a closed topic

**Audience**: PI

**Synopsis**: `umbod reopen <topic> --confirm`

**Behavior**: Flips `state: closed → active`. `--confirm` is required
because reopening a closed topic crosses a deliberate boundary (every cycle
it ran was already folded into the PI working branch by `finish-cycle`).
`topic/<slug>` still exists — nothing deletes it at close — so future cycle
commits already have a place to land, and the
checkout of `topic/<slug>` will happen at the next `umbod begin-cycle`. Must run on the PI
working branch (default `main`; see `umbod.pi.branch`); invoking from a
`topic/<slug>` worktree is refused.

**Flags**:
- `--confirm`: required acknowledgement that reopen is intentional.

**Exit codes**:
- 0: reopened.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): `--confirm` missing, topic is not `closed`, or invoked off the PI working branch.

**Examples**:

    $ umbod reopen crp-structure-function --confirm
    ▏ reopened topic crp-structure-function: closed → active

    $ umbod reopen crp-structure-function
    ▏ error[E_REFUSED]: umbod reopen requires --confirm

**See also**: `../../../references/folder-spec.md` §4, `../../../references/git-discipline.md` §2.

### `umbod close` — mark a topic done

**Audience**: PI

**Synopsis**: `umbod close <topic>`

**Behavior**: Sets `state: closed`, and nothing else. No merge is performed
and no branch is deleted: every closed cycle already reached the PI working
branch through `finish-cycle`'s `--no-ff` merge-back, so nothing is left to
fold in at close, and `topic/<slug>` survives so the topic stays
`umbod reopen`-able. `umbod close` does not change any checkout, and it
never prompts — the CLI is non-interactive by design and exposes no
`--confirm` on this command. Must run on the PI working branch (default
`main`; see `umbod.pi.branch`); invoking from a `topic/<slug>` worktree is
refused.

**Flags**: none on the current surface.

**Exit codes**:
- 0: topic closed.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): invoked off the PI working branch.

**Examples**:

    $ umbod close crp-structure-function
    ▏ closed topic crp-structure-function: active → closed

**See also**: `../../../references/git-discipline.md` §1 (`--no-ff` rationale for
the cycle-boundary merge-back), §2 (branch checkout ownership).

### `umbod priority` — set topic priority

**Audience**: PI

**Synopsis**: `umbod priority <topic> <high|normal|low>`

**Behavior**: Updates `priority:` in `STATUS.md`. The new value drives
topic-selection ranking on the next `umbod next` — there is no in-flight
rebalance of an active cycle. Must run on the PI working branch (default
`main`; see `umbod.pi.branch`); invoking from a `topic/<slug>` worktree is
refused.

**Flags**: none. The level is a positional `value_enum`.

**Exit codes**:
- 0: priority updated.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): invoked off the PI working branch.
- 2 (argument parser): `<LEVEL>` not one of `high`/`normal`/`low`. Rejected before
  any handler runs, so this is not `E_SCHEMA` despite sharing the exit code — see §3.

**Examples**:

    $ umbod priority crp-structure-function high
    ▏ priority topic crp-structure-function: normal → high

**See also**: `../../../references/folder-spec.md` §3 (STATUS schema).

---

## 5. PI read

### `umbod doctor` — diagnose the install, its update status and the environment

**Audience**: Shared

**Synopsis**: `umbod doctor [-O, --offline]`

**Behavior**: Reports how this binary was installed, whether a newer
release exists, whether a local build still matches its source, and
environment sanity (PI working branch, agent identity, current branch).
A stale binary is the usual cause of prompt↔CLI drift ("unrecognized
subcommand / flag"), so this is the first thing to run when the CLI
behaves unexpectedly.

The install source is fixed when the binary is built: `registry` for a
build of a published crate (`cargo install umbod`), `local` for a build
inside a git checkout (`cargo install --path`, `cargo build`), `unknown`
for neither. What the rest of the report checks depends on it:

| Install source | Staleness | Update | Exit |
|---|---|---|---|
| `registry` | `not_applicable` (no source tree to compare) | asks the crates.io sparse index for a newer stable release; `skipped` with `--offline` | always 0 |
| `local` | compares the build SHA with the HEAD of its source directory | `skipped` | 0 or 7, see below |
| `unknown` | as `local`; when the source cannot be found the message adds `cargo install umbod --locked` | `skipped` | 0 or 7, see below |

The update lookup is one HTTPS GET of `https://index.crates.io/um/bo/umbod`
with a 3 second overall timeout and a `User-Agent: umbod/<version>`
header, nothing else. It honours the proxy environment variables
(`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`, in either case), and
it adds up to 3 seconds to a registry `doctor` run unless `--offline`.
Yanked releases and pre-releases are ignored. Its verdict is `current`,
`available` (the report then names the newest version and the command
`cargo install umbod --locked`), `unreachable` (timeout, DNS or TLS
failure, a malformed index, a crate the index does not know yet, or an
index that lists no installable release) or `skipped`. `unreachable` is a
warning, never a failure, and is never reported as `current`. An install
newer than the newest published release is `current` and says so.

The report also lists the `umbod` that `PATH` resolves to when it is not
this binary (`shadowed-by`), and plain facts about `git` and the cargo bin
directory (`$CARGO_HOME/bin`, default `~/.cargo/bin`) being on `PATH`.

**Flags**:
- `-O, --offline`: skip the crates.io lookup and make no network call.
  Also enabled by the environment variable `UMBOD_OFFLINE`, parsed the
  way clap's falsey parser reads it: unset, empty, `0`, `false`, `no`,
  `off`, `n` or `f` leave the lookup on; any other value (`1`, `true`,
  `yes`, a typo) turns it off, the fail-safe direction (no network).

**Output**: sections `Install`, `Update`, `Staleness`, `Environment` and
`Tools` in human and `llm` modes. `-F json` keeps the `staleness`,
`staleness_message` and `env` keys and shapes and adds `install`
(`source`, `version`, `binary`, `shadowed_by`), `update` (`status`,
`latest`, `command`, `message`) and `tools` (`git_on_path`,
`cargo_bin_on_path`). `staleness` is one of `ok`, `warn`, `stale`,
`unknown`, `not_applicable`; `update.status` is one of `current`,
`available`, `unreachable`, `skipped`.

**Exit codes**:
- 0: healthy — or the only issue is a dirty source tree, an unreachable
  index or a newer release, which are emitted as warnings rather than
  failures. A registry install always exits 0.
- 7 (`E_REFUSED`): a local or unknown build is stale (its build SHA
  differs from HEAD at the source dir) or its source directory is
  unknown; rebuild with `cargo install --path <source>` (or move to the
  release with `cargo install umbod --locked`) and re-run.

**Examples**:

    $ umbod doctor

### `umbod status` — per-topic dashboard

**Audience**: PI

**Synopsis**: `umbod status [-d, --detailed]`

**Behavior**: Lists every topic with its state, priority, last-cycle
number, mtime of last PI signal, and the stall counter. The
"morning-coffee command" — the one a PI runs to plan the day. Computed
live from filesystem ground truth; no caches.

Also prints one **cycle advisory** line per topic whose latest on-disk
`cycle-NNN/` is open (no close commit, no `cycle/<slug>/<NNN>` tag) or is
finalized but lacks its tag. The line states git facts only: the cycle,
the close commit's short OID, the tag name, and that tags are not pushed
by default (a clone made without tags has none). A finalized cycle is
never reported as open. This advisory used to be printed by the
now-removed `wake` command; it is now surfaced here since `status` is
the dashboard a PI actually runs to see what needs attention.

**Flags**:
- `-d, --detailed`: include the full STATUS frontmatter for each topic.

**Exit codes**:
- 0: success.
- 6 (`E_IO`): underlying I/O failure walking `__threads__/`.

**Examples**:

    $ umbod status
    topic                   state            priority  last-outcome  open-Qs  escalated  age(days)  stall
    crp-structure-function  pi-reviewed      high      open          2        no         0          0/3
    demo-topic              pi-reviewed      normal    -             0        no         0          0/3
    demo-topic-two          pi-reviewed      normal    -             0        no         0          0/3
    grant-2026-jst          needs-pi-review  normal    -             0        no         0          0/3

**See also**: `../../../references/folder-spec.md` §3 (computed-live fields), §5 (stall
counter), `../../../references/cycle-protocol.md` §1.

### `umbod show` — full topic detail

**Audience**: PI

**Synopsis**: `umbod show <topic>`

**Behavior**: Renders the full `STATUS.md` frontmatter, the latest
cycle's outcome and `next_decision`, the list of open questions, and the
last few commits on `topic/<slug>`. Single page; no follow-on commands
needed.

The INBOX section lists each entry as `N-003 [ID 1a2b3c4...]  <preview>`
(legacy unkeyed entries show `[ID ...]` only). `--json` carries the
same entries under `inbox[]` with `key` (`null` for unkeyed entries),
the full 64-hex `id` that `umbod inbox-ack --items` accepts, `preview`
and `full_text`. The PI edits by `key` (`umbod inbox -i`); agents ack
by `id`.

**Flags**: none.

**Exit codes**:
- 0: rendered.
- 2 (`E_SCHEMA`): the topic's `STATUS.md` or `QUESTIONS.md` frontmatter is malformed.
- 4 (`E_NOTFOUND`): topic not found.

**Examples**:

    $ umbod show crp-structure-function
    ▏ crp-structure-function
    ▏ Status
    ▏   state: pi-reviewed
    ▏   derived_state: pi-reviewed
    ▏   priority: high
    ▏   review_cadence: per-cycle
    ▏   stall_threshold: 3
    ▏   escalation_reason: -
    ▏   proposed_resolution: false

    ▏ Intent
    ▏ ---
    ▏ topic: crp-structure-function
    ▏ created: <date>
    ▏ ---
    ▏ Brief
    ▏
    ▏ <PI fills this in>

    ▏ Latest cycle: cycle-000
    ▏ HANDOFF.md
    ▏ ---
    ▏ cycle: 0
    ▏ topic: crp-structure-function
    ▏ artifacts:
    ▏   - reports/crp-structure-function/r01-knowledge.md
    ▏ roadmap_refs: []
    ▏ next_decision: scan literature for canonical knot variants
    ▏ outcome: open
    ▏ ---
    ▏ Cycle 000 HANDOFF
    ▏
    ▏ Outcome: open
    ▏
    ▏ Next decision: scan literature for canonical knot variants
    ▏ WORKLOG.md
    ▏ WORKLOG — crp-structure-function cycle-000
    ▏
    ▏ Decision record
    ▏
    ▏ Work executed
    ▏
    ▏ Verifier verdict
    ▏
    ▏ Continuity notes
    ▏
    ▏   - investigated the disulfide pattern; filed report r01

    ▏ Open questions (2)
    ▏   - Q-001  Concentration range for the binding assay? [soft]
    ▏   - Q-003  another soft question mid-cycle [soft]

    ▏ Inbox (0)
    ▏ (none)

    ▏ Recent commits
    ▏   - <sha>  chore(crp-structure-function): consume pi-reviewed
    ▏   - <sha>  pi-ack(crp-structure-function): acknowledge review (STATUS)
    ▏   - <sha>  chore(crp-structure-function): close cycle-000
    ▏   - <sha>  Merge topic/crp-structure-function into main (close cycle-000)
    ▏   - <sha>  docs(crp-structure-function): file r01 knowledge report; record Q-001..Q-003
    ▏   - <sha>  chore(crp-structure-function): consume 2 inbox item(s) for cycle-000
    ▏   - <sha>  chore(crp-structure-function): consume 2 inbox item(s) for cycle-000
    ▏   - <sha>  chore(crp-structure-function): write WORKLOG template for cycle-000
    ▏   - <sha>  pi-ack(crp-structure-function): acknowledge review (INBOX)
    ▏   - <sha>  chore(crp-structure-function): state change closed → active

**See also**: `../../../references/folder-spec.md` §3, `../../../references/cycle-protocol.md` §3 (manifest order).

### `umbod next` — select the next topic

**Audience**: Shared

**Synopsis**: `umbod next [-e, --explain]`

**Behavior**: The canonical topic-selection step — step 0 of the LLM
cycle script, and the command that opens every cycle:
`next → diff → begin-cycle → finish-cycle → abort-cycle` (see
`../../../references/cycle-protocol.md` §2). Enumerates every
`__threads__/<topic>/`, evaluates each one through the single shared
eligibility predicate, ranks the eligible topics by `(priority,
first-cycle bump, last-cycle mtime)`, and prints the winner. `next` is
**pure read-only preview**: it does not switch worktree, does not check
out `topic/<slug>`, and does not mutate `STATUS.md` or any other file.
The LLM runs `next`, reads the winning slug, and passes that slug as the
positional argument to `umbod begin-cycle`, which performs the actual
checkout and cycle-open side effects.

A topic is eligible iff its state is `active` or `pi-reviewed` **and**
it has zero open hard questions in `QUESTIONS.md`. Every exclusion
carries a fixed, PI-facing reason:

- `needs-pi-review` → **always** excluded, reason `` run `umbod ack` ``.
  There is no file-signal reactivation — the PI must explicitly `ack`
  before the topic is selectable again.
- `active` / `pi-reviewed` with one or more open **hard** questions →
  excluded, reason `` blocked: N open hard question(s) ``. This is
  *derived* live from `QUESTIONS.md` content at evaluation time (via
  the same count `umbod ask --hard` gates on), not a persisted STATUS
  flip; a persisted legacy `blocked` state (from before this predicate
  existed) is excluded the same way. Open **soft** questions never
  exclude a topic.
- `paused` / `stalled` / `closed` → excluded with their own PI-facing
  reasons (`` state paused (run `umbod resume`) ``, etc.).
- a topic whose `STATUS.md` cannot be read (missing, no frontmatter,
  invalid YAML or schema) → excluded, never the winner, reason
  `STATUS.md unreadable (<path>): <parser diagnostic>`. It does not stop
  `next` from choosing among the healthy topics, and `next` still exits 0.
  The topic shows in the `--explain` trace with state `invalid` and
  priority `unknown`; the `--json --explain` row keeps the same keys as
  any other candidate (`excluded_reason` carries the text above). Without
  `--explain` the broken topic is not mentioned.

With `--explain`, prints the full ranking trace: every candidate's
state and priority, plus either its selection rationale or its
exclusion reason — useful for the PI asking "why isn't this topic
coming up" and for the LLM double-checking a `no_eligible_topic` result.

**Flags**:
- `-e, --explain`: print the ranking inputs and per-candidate rationale.

**Exit codes**:
- 0: a topic was chosen, or no topic was eligible (`no_eligible_topic`
  payload). Both are legal terminal states — the LLM exits cleanly on
  the latter rather than treating it as a failure. A topic with an
  unreadable `STATUS.md` does not change this.
- 4: `__threads__/` is absent.

**Examples**:

    $ umbod next --explain
    ▏ next selection: crp-structure-function
    ▏ ranking trace
    ▏   - crp-structure-function [pi-reviewed] priority=high  selected: yes (priority + tiebreak winner)
    ▏   - demo-topic [pi-reviewed] priority=normal  selected: no (lower priority / newer cycle than winner)
    ▏   - demo-topic-two [pi-reviewed] priority=normal  selected: no (lower priority / newer cycle than winner)
    ▏   - grant-2026-jst [needs-pi-review] priority=normal  excluded: run `umbod ack`

**See also**: `../../../references/cycle-protocol.md` §2 (Step 0), `../../../references/folder-spec.md` §4
(the eligibility predicate), `umbod begin-cycle` (§7, the next step in the cycle).

### `umbod validate` — validate every topic

**Audience**: Shared

**Synopsis**: `umbod validate`

**Behavior**: Walks every `__threads__/<topic>/` and runs the
hook-side invariants — schema, topic/folder agreement, conflict markers,
INTENT-write protection, tagged-cycle staging guard, and the post-hoc
cycle immutability digest. Each violation carries one of these codes:

- STATUS frontmatter schema (`status-frontmatter-schema`)
- STATUS `topic` equal to its `__threads__/<slug>/` folder name
  (`status-topic-mismatch`)
- QUESTIONS format (`questions-malformed`)
- QUESTIONS struck header and `*dismissed:*` tombstone agree
  (`question-strike-drift`)
- INTENT presence (`intent-missing`)
- required PI files present (`missing-pi-file`)
- no leftover merge-conflict markers (`conflict-markers`): a line-anchored
  `<<<<<<< `, `=======` and `>>>>>>> ` in that order, in the STATUS body
  (below the frontmatter), INTENT.md, INBOX.md or QUESTIONS.md. Lines inside
  fenced code blocks (``` or ~~~) are skipped, and a lone `=======` is a
  Markdown setext underline, not a marker
- cycle-dir immutability digest, post-hoc (`cycle-dir-hash-drift`): the
  digest of a tagged cycle's files differs from the one stored at
  `refs/umbod/cycle-hashes/<slug>/<NNN>`
- staged paths under a *tagged* cycle dir at commit time
  (`tagged-cycle-staged`) — finalized cycles are immutable
- INTENT.md staged on a `topic/*` branch
  (`intent-write-on-topic`) — INTENT.md is PI-write-only

**Advisories**: a fact that is not a violation is printed as a `note:`
line under its topic and listed in the `advisories` array of the `--json`
envelope (per report as strings, and flat at the top level as
`{topic, message}` objects; empty arrays when there are none). Advisories
never change the exit code, because the pre-commit hook is `umbod validate`
and a violation would block every commit. Today there is one: a tagged
cycle whose `refs/umbod/cycle-hashes/<slug>/<NNN>` ref is absent from this
repository (a normal clone fetches tags, not `refs/umbod/*`); immutability
is not checked for that cycle. An edited sealed file whose ref is present
is still `cycle-dir-hash-drift`.

`validate` is a pure detector: it reads the project and reports, and
never writes a file.

The orphan-cycle predicate (`cycle-NNN/` on disk with no
`cycle/<slug>/<NNN>` tag) is **not a validate check and not enforced by
the hook**: an open cycle dir is structurally untagged between
`begin-cycle` and `finish-cycle`, so the hook would reject every
legitimate mid-cycle commit. It is detected at `umbod status` (one-line
advisory, §5) and at `umbod begin-cycle` (refuse-to-overwrite path).
Branch alignment is also *not* checked here — that precondition lives in
`umbod begin-cycle`, so PI commits from the PI working branch do not trip
the pre-commit hook.

**Exit codes**:
- 0: every topic is clean.
- 1 (`E_VALIDATION`): at least one violation was reported (advisories do not count).

**Examples**:

    $ umbod validate
    umbod validate
    crp-structure-function (10 checks)
      status: clean

    demo-topic (10 checks)
      status: clean

    demo-topic-two (10 checks)
      status: clean

    grant-2026-jst (1 violation(s) across 1 checks)
      code: status-frontmatter-schema
      file: __threads__/grant-2026-jst/STATUS.md
      message: invalid STATUS schema in __threads__/grant-2026-jst/STATUS.md: `stall_threshold` must be >= 1

    error: 4 topic(s), 1 violation(s)

**See also**: `../../../references/folder-spec.md` §3 (schema).

### `umbod log` — render a cycle's WORKLOG/HANDOFF

**Audience**: Shared

**Synopsis**: `umbod log <topic> [-c, --cycle <N>]`

**Behavior**: Concatenates `cycles/cycle-NNN/HANDOFF.md` and
`cycles/cycle-NNN/WORKLOG.md` for the named cycle (or the latest if
omitted) and renders them inline. Saves the PI from `cd`-ing into the
worktree and the LLM from re-deriving the path.

**Flags**:
- `-c, --cycle <N>`: specific cycle number; default is the latest cycle.

**Exit codes**:
- 0: rendered.
- 4 (`E_NOTFOUND`): topic not found, or cycle number does not exist.

**Examples**:

    $ umbod log crp-structure-function
    crp-structure-function — cycle index (1 cycles)
    cycle      outcome  summary
    cycle-000  open     Outcome: **open**

    $ umbod log crp-structure-function --cycle 0
    crp-structure-function cycle-000
    HANDOFF.md
    ---
    cycle: 0
    topic: crp-structure-function
    artifacts:
      - reports/crp-structure-function/r01-knowledge.md
    roadmap_refs: []
    next_decision: scan literature for canonical knot variants
    outcome: open
    ---
    Cycle 000 HANDOFF

    Outcome: open

    Next decision: scan literature for canonical knot variants

    WORKLOG.md
    WORKLOG — crp-structure-function cycle-000

    Decision record

    Work executed

    Verifier verdict

    Continuity notes

      - investigated the disulfide pattern; filed report r01

**See also**: `../../../references/folder-spec.md` §1 (cycle dir layout), `../../../references/cycle-protocol.md`
§3 (manifest order).

### `umbod search-reports` — search `__reports__/`

**Audience**: Shared

**Synopsis**: `umbod search-reports <query> [-t, --topic <slug>] [--type <kind>]`

**Behavior**: Free-text search over `__reports__/<topic>/*.md`. Optional
filters by topic and report type. Prints matching path + line excerpts.
Useful for the PI's "where did we see this before?" query and for the
LLM's cycle-start context-gathering.

**Flags**:
- `-t, --topic <slug>`: restrict to a single topic's reports.
- `--type <analysis|issue|test|knowledge>`: restrict by writing-reports
  taxonomy. (The set is a scaffold-time placeholder; the writing-reports
  extension owns the canonical taxonomy.)

**Exit codes**:
- 0: search completed (zero matches still exits 0).
  (A `--topic` naming no existing topic is not an error: the search reports zero
  matches and exits 0, the same as any other empty result.)

**Examples**:

    $ umbod search-reports disulfide --topic crp-structure-function
    __reports__/crp-structure-function/r01-knowledge.md
      path: __reports__/crp-structure-function/r01-knowledge.md
      meta: topic=crp-structure-function  name=knowledge.md
      - 1: # r01 - knowledge - disulfide pattern survey
      - 3: Findings on the inhibitor-cystine-knot disulfide pattern for

**See also**: the `writing-reports` skill, `../../../references/folder-spec.md` §10.

---

## 6. PI signaling

### `umbod ack` — acknowledge a cycle

**Audience**: PI

**Synopsis**: `umbod ack <topic>`

**Behavior**: The minimum-friction "I reviewed, looks good, continue"
signal. On a `needs-pi-review` topic it sets the persisted state to
`pi-reviewed` (FSM edge) and resets the stall counter. `pi-reviewed` is
selection-eligible just like `active`, so the topic is selectable on the next
`umbod next`; `begin-cycle` then consumes it back to `active` once the LLM picks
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
the `→ pi-reviewed` STATUS write itself), `umbod ack` commits those four
files on the PI working branch (default `main`; see `umbod.pi.branch`) with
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
- 7 (`E_REFUSED`): topic is `paused` or `closed` (use `umbod resume` /
  `umbod reopen` first), or invoked off the PI working branch.

**Examples**:

    $ umbod ack crp-structure-function
    ▏ ack topic crp-structure-function: → pi-reviewed; 1 file committed (<sha>)

**See also**: `../../../references/folder-spec.md` §4 (the `pi-reviewed`
state) and §5 (resolution-shaped signals), Commit conventions (above) for
the `pi-ack` type.

### `umbod inbox` — add, edit, or remove an INBOX entry

**Audience**: PI

**Synopsis**:

    umbod inbox -t <topic-pattern> "<text>" [--re-cycle <N>]
    umbod inbox -t <topic-pattern> -i <N-NNN> "<text>" --add
    umbod inbox -t <topic-pattern> -i <N-NNN> "<text>" --replace [--re-cycle <N>]
    umbod inbox -t <topic-pattern> -i <N-NNN> --remove

**Behavior**: The PI's only write path into `INBOX.md` — the file is
not hand-edited (see `../../../references/folder-spec.md` §7). The
grammar mirrors `umbod answer`: `-t` names the topic, `TEXT` is
positional, and `-i` with one mode flag targets an existing entry.

- **(default) new entry**: appends a block `N-NNN` / UTC timestamp /
  body, minting the next key (`N-<max+1>` over the entries currently in
  the file, so keys restart once `inbox-ack` drains the file). With
  `--re-cycle <N>` the body starts with a line-anchored `re: cycle-NNN`
  so `classify_signal` counts it as resolution-shaped for the
  stall-counter reset at `finish-cycle` (it does not reactivate a
  `needs-pi-review` topic; only `umbod ack` does).
- **`--add`**: appends `TEXT` as new line(s) at the end of the entry's
  body. Key and timestamp are kept.
- **`--replace`**: replaces the entry's body with `TEXT`. Key and
  timestamp are kept; an old `re:` line goes with the old body unless
  `--re-cycle <N>` writes a new one.
- **`--remove`**: deletes the entry block. `TEXT` is forbidden.

Blank lines inside `TEXT` are collapsed so one invocation is always
exactly one entry. `TEXT` is required except with `--remove`, and empty
or whitespace-only `TEXT` is refused. `-i` and a mode flag require each
other, and `--re-cycle` is accepted only for a new entry or
`--replace` — all checked before any I/O. Every other entry, including
legacy unkeyed blocks written before keys existed, is left
byte-identical. Legacy blocks have no key, so `-i` cannot target them.

`-t/--topic` resolves exactly like `umbod answer -t`: an exact slug,
glob, or substring matching one topic; several matches are refused
(`E_REFUSED`, exit 7) listing every candidate. `-i/--id` is an exact
key; unpadded forms canonicalize (`N-3` targets `N-003`).

All writes take the topic's blocking INBOX lock, so concurrent writers
wait their turn and always mint distinct keys. Must run on the PI
working branch (default `main`; see `umbod.pi.branch`); invoking from a
`topic/<slug>` worktree is refused. Like `umbod answer`, it writes the
working-tree file only; `umbod ack` commits it.

The older shape `umbod inbox <topic> -a, --append "<text>"` still
works for scripts, hidden from `--help`, and prints a one-line note
naming the new form on stderr. It cannot be combined with `-i` or a
mode flag.

**Flags**:
- `-t, --topic <pattern>`: topic to write to (required).
- `-i, --id <N-NNN>`: entry to edit; requires one of `--add`,
  `--replace`, `--remove`.
- `--add` / `--replace` / `--remove`: edit mode; each requires `-i`.
- `--re-cycle <N>`: reference an earlier cycle (new entry or
  `--replace` only).

**Exit codes**:
- 0: written.
  (No `E_CONFLICT` is possible here: writes take a **blocking**
  `flock`, so a racing writer waits its turn rather than being rejected.)
- 2: flag combination refused by the parser (a mode without `-i`, `-i`
  without a mode, two modes, `--re-cycle` with `--add`/`--remove`).
- 4 (`E_NOTFOUND`): topic not found, or no entry with that key.
- 7 (`E_REFUSED`): ambiguous topic pattern, or invoked off the PI
  working branch.
- 8: missing, empty, or forbidden `TEXT`, or missing `-t`.

**Examples**:

    $ umbod inbox -t crp-structure-function "please prioritise the migration path"
    ▏ new N-001 in crp-structure-function

    $ umbod inbox -t crp-structure-function -i N-1 --add "start with the read path"
    ▏ add N-001 in crp-structure-function

    $ umbod inbox -t crp-structure-function -i N-4 --replace "context: freeze window starts the Friday after next"
    ▏ replace N-004 in crp-structure-function

    $ umbod inbox -t crp-structure-function -i N-5 --remove
    ▏ remove N-005 in crp-structure-function

**See also**: `../../../references/folder-spec.md` §5, §7 (INBOX entry format, keys and the `re:` tag).

### `umbod questions` — cross-topic question dashboard (read-only)

**Audience**: Shared

**Synopsis**:

    umbod questions
    umbod questions --topic <pattern>
    umbod questions --id <pattern>
    umbod questions --status open,answered,dismissed
    umbod questions --status all
    umbod questions --show pair|question|answer
    umbod questions --full

**Behavior**: Read-only. Mutating a question (answering, dismissing,
clearing, revising, withdrawing) is done via the `umbod answer` (PI) /
`umbod ask` (LLM) verbs, never here. Two render shapes, dispatched on
whether any read filter is set:

**Digest mode (no read flag set — the morning-coffee view)**: bare
`umbod questions` renders a per-topic digest. For each topic it shows
the current display state (`active`/`blocked`/… — `blocked` is a
derived overlay, never a persisted STATUS value; see
`../../../references/folder-spec.md` §5), the latest `next_decision`
from the most recent `HANDOFF.md`, and every **open** question. This is
the command to run when arriving at the terminal to see what the LLM
left for you. Hard questions are rendered unmarked (they gate the
cycle); soft questions carry a `[soft]` tag and do not block. `--full`
does not switch to digest mode on its own — it only changes how table
rows render (see below) — so a bare `umbod questions --full` still
renders the digest, unaffected by `--full`.

**Table mode (any of `-t`/`-i`/`-s`/`--show` set)**: switches to
a flat one-row-per-question table. All four filters combine freely and
are additive (AND, not mutually exclusive):

- `-t/--topic <pattern>` — glob (`*`/`?`) if the pattern contains a
  glob character, else substring match against the topic slug. Every
  matching topic's questions are included (unlike `umbod answer`,
  which requires the pattern to resolve to exactly one topic).
- `-i/--id <pattern>` — glob against the zero-padded id if the pattern
  contains a glob character (e.g. `Q-01*` matches `Q-010`–`Q-019`),
  else exact-or-prefix match against the zero-padded id (e.g. `Q-01`
  also reaches the `Q-010`–`Q-019` decade; `Q-001` is exact). **This is
  a prefix test over the padded string, not a canonicalizing parse**:
  a bare `Q-1` does NOT reach `Q-001` — read literally, it is a prefix
  that only starts matching once a `Q-1xx` question exists, so in a
  project with fewer than 100 questions `umbod questions -i Q-1` prints
  "(no questions match the filter)". This is the opposite of `umbod
  answer`/`umbod ask`'s `-i`, which canonicalizes `Q-1` → `Q-001`
  exactly (see §6 `umbod answer`) — the two commands' `-i` do not share
  a resolution axis on purpose (`src/matcher.rs`'s module doc calls
  these the glob/prefix READ axis vs. the exact/canonical MUTATION
  axis), but it is easy to get bitten by typing `-i Q-1` here expecting
  the same exact-match behavior `umbod answer -i Q-1` gives you.
- `-s/--status <open|answered|dismissed|all>` — comma-separated and/or
  repeatable (e.g. `--status open,answered`). Unset defaults to `open`
  only. `all` expands to all three.
- `--show <pair|question|answer>` — a render filter, not a row filter:
  it never drops a matching row, it only chooses which part of it to
  print. Defaults to `pair` (both question and answer).

**Empty-result hint**: an empty `-i/--id` filter result is not
necessarily silent. If zero-padding the typed pattern (the same
rewrite `umbod answer`/`umbod ask` apply via `canonicalize_q_id`)
lands on a question id that (a) actually exists and (b) would still be
visible under every other active filter (`-t`, `-s`), the empty
banner names it:

    $ umbod questions -i Q-1
    (no questions match the filter — did you mean Q-001? bare -i Q-1 is a
    prefix over zero-padded ids, so it selects the Q-1xx range)

Two cases stay silent on purpose — do not expect the hint to fire on
every empty `-i` result:
- **No padding would help**: e.g. `-i Q-999` when no such question
  exists at all — the plain `(no questions match the filter)`, no
  hint.
- **The padded id exists but the active filters would still exclude
  it**: most commonly hit through the *default* `--status` filter,
  which is open-only. `umbod questions -i Q-1` against an
  already-*answered* `Q-001` prints the bare banner with no hint —
  naming `Q-001` would be misleading, since the reader would still see
  nothing after retyping `-i Q-001` under the same default status.
  Pass `--status all` (or the specific status) to see both the row and
  the hint. `-t` narrows the candidate pool the same way: only
  questions in topics `-t` already selected are considered.

The hint is a human-render-only affordance shared by the table and
`--full` cards paths (both call the same banner builder). `--json` and
`--format llm` are unaffected — they stay a plain empty array /
`(none)` regardless of whether the hint would have fired.

Per-question priority is surfaced in every mode: `[soft]` prefix in
the human render, `"priority": "soft"|"hard"` field in JSON. Legacy
questions without a recorded priority parse as hard. See `umbod ask
--hard` for the soft/hard semantics.

**`--full` cards (human output only)**: renders the matching table rows
as wrapped reading cards — one section per row — instead of the
fixed-width table. `--show` narrows the cards the same way it narrows
the table: `--show question` keeps the id title, the `topic`/`asked`/
`status` key-values, and the prompt, dropping the answer and dismissal
sections; `--show answer` drops the prompt and keeps the answer (or
its `(no answer registered)` placeholder) plus, when the row is
dismissed, the dismissal reason — the dismissal tombstone travels with
the answer half, since it describes how the question was resolved, not
what was asked. Unset (`pair`, the default) keeps every section, the
pre-`--show`-aware behavior. Composes with `-t`/`-i`/`-s` for
filtering. `--json` and `--format llm` are byte-identical whether or
not `--full` is passed, and regardless of `--show`.

**Flags**:
- `-t, --topic <PATTERN>`: restrict to topics matching a pattern.
- `-i, --id <PATTERN>`: restrict to questions whose id matches a
  pattern — glob, or exact-or-prefix over the zero-padded id (`Q-1`
  is a literal prefix here, not a canonicalized exact id; see above).
- `-s, --status <open|answered|dismissed|all>`: comma-separated and/or
  repeatable status filter; default (unset) is `open`.
- `--show <pair|question|answer>`: render filter; default `pair`.
- `-f, --full`: cards view instead of the table (human output only).

**Exit codes**:
- 0: rendered (empty result is still 0).
- 4 (`E_NOTFOUND`): topic enumeration failed, or `QUESTIONS.md` for a
  matched topic failed strict parsing.

**Retired**: `--all`, `--open`, and `--answered` no longer exist on
this command — clap rejects them as unrecognized arguments (exit 2, a
usage error, not an `UmbodError` variant). Use `--status all` for the
old `--all` behavior together with `-t <pattern>` for cross-topic
scope; use `--status open` / `--status answered` (or the unset
default) for the old `--open` / `--answered` filters.

**Examples**:

    $ umbod questions
    crp-structure-function [pi-reviewed]
    ▏   state: pi-reviewed
    ▏   next: scan literature for canonical knot variants
    ▏ open questions (2)
    ▏   - Q-001 Concentration range for the binding assay? [soft]
    ▏   - Q-003 another soft question mid-cycle [soft]

    ▏   latest cycle: cycle-000

    demo-topic [pi-reviewed]
    ▏   state: pi-reviewed
    ▏   next: (no cycle yet)
    ▏ open questions (1)
    ▏   - Q-002 Should we widen scope to mutants? [soft]


    demo-topic-two [pi-reviewed]
    ▏   state: pi-reviewed
    ▏   next: (no cycle yet)
    ▏ open questions: (none)

    grant-2026-jst [needs-pi-review]
    ▏   state: needs-pi-review
    ▏   next: (no cycle yet)
    ▏ open questions: (none)

    $ umbod questions --status all
    topic                   id     prompt                                                        asked  answer                                                        status
    crp-structure-function  Q-001  [soft] Concentration range for the binding assay?             0      (no answer registered)                                        open
    crp-structure-function  Q-002  Revised: does the disulfide pattern match the canonical k...  0      (no answer registered)                                        dismissed
    crp-structure-function  Q-003  [soft] another soft question mid-cycle                        0      (no answer registered)                                        open
    demo-topic              Q-001  [soft] Concentration range for the binding assay?             -      0.5 nM to 10 uM, log-spaced (corrected lower bound) — PI,...  answered
    demo-topic              Q-002  [soft] Should we widen scope to mutants?                      -      (no answer registered)                                        open
    demo-topic              Q-003  [soft] Should the batch job alert on partial failures?        -      yes, page on-call above a 5 percent failure rate — PI, 20...  answered
    (6 questions)

    $ umbod questions --id Q-002 -t demo-topic --status all --full
    Questions
    Q-002 [soft]
    ▏   topic: demo-topic
    ▏   asked: -
    ▏   status: dismissed
    ▏ Should we widen scope to mutants?
    ▏ answer
    ▏ (no answer registered)

    ▏ dismissed
    ▏ Question was dismissed by the PI on <date>. Last cycle prior to dismissal
    ▏ was: (none)


    (1 question)

    $ umbod questions -t demo-topic -i Q-1
    (no questions match the filter)

The example above looks silent, but it is the "excluded by `--status`"
case, not the "no padding helps" case: `Q-001` exists, but the default
status filter is open-only and `Q-001` is `answered` — naming it would
be a lie, since retyping `-i Q-001` under the same default would show
nothing either. Widening the status filter surfaces both the row and
the hint:

    $ umbod questions -t demo-topic -i Q-1 --status all
    (no questions match the filter — did you mean Q-001? bare -i Q-1 is a prefix over zero-padded ids, so it selects the Q-1xx range)

**See also**: `../../../references/folder-spec.md` §6 (QUESTIONS format,
including the `*dismissed:*` tombstone), `umbod answer` (below, the
PI-facing mutation verb), `umbod ask --hard` for the soft/hard priority
distinction.

### `umbod answer` — answer, replace, dismiss, or clear a question

**Audience**: PI

**Synopsis**:

    umbod answer -t <topic-pattern> -i <Q-NNN> "<text>"
    umbod answer -t <topic-pattern> -i <Q-NNN> "<text>" --replace
    umbod answer -t <topic-pattern> -i <Q-NNN> "<text>" --add
    umbod answer -t <topic-pattern> -i <Q-NNN> [reason] --dismiss
    umbod answer -t <topic-pattern> -i <Q-NNN> --clear

**Behavior**: The PI-facing question mutation verb — the write-side
counterpart to the read-only `umbod questions`. Exactly one of four
modes applies per invocation, selected by a clap `ArgGroup` so at most
one bare-boolean flag may be set; none set is the default "fill" mode:

- **(default) fill**: writes `TEXT` into an open question's empty
  `*answer:*` block, signed `<text> — PI, <UTC-date>`. Refused if the
  question already has an answer (`E_REFUSED`; the message names
  `--replace`/`--add` as the way through).
- **`--replace`**: overwrites an existing answer body entirely. Refused
  with "nothing to replace" (`E_REFUSED`) if the question has no answer
  yet — omit `--replace` to fill it instead.
- **`--add`**: appends `TEXT`, newly signed, on a new line below the
  existing answer body. Refused with "nothing to add to" (`E_REFUSED`)
  if the question has no answer yet — omit `--add` to fill it instead
  (mirrors `--replace`'s refusal; before this was enforced, `--add` on
  a fully-open question silently behaved as a plain fill instead of
  refusing). Both `--replace` and `--add` report the same `answered →
  answered` transition on success (the status does not change);
  `verb_object` in the summary line distinguishes them by wording.
- **`--dismiss`**: writes a `*dismissed:*` tombstone (see
  `../../../references/folder-spec.md` §6) with actor `PI`. `TEXT` here
  is an optional reason; when empty or omitted it auto-fills
  `"Question was dismissed by the PI on <date>. Last cycle prior to
  dismissal was: cycle-NNN"` (or `(none)` with no prior cycle). Refused
  if the question is already dismissed (`E_REFUSED`) — dismissal is a
  one-way tombstone; run `--clear` first to undo it.
- **`--clear`**: removes exactly one terminal layer, topmost first —
  the dismissal tombstone if present, else the answer body. Never
  removes both in one call. Refused with "nothing to clear"
  (`E_REFUSED`) if neither is present. `TEXT` is forbidden with
  `--clear`. When clearing the tombstone reveals a still-present prior
  answer (dismissal never clears an answer underneath it), the human
  summary names it: `cleared dismissal; revealed existing answer:
  <answer>`, truncated with ASCII `...` past 120 characters. `--json`
  and `--format llm` always carry the full untruncated answer in
  `detail`; only the human-mode line is capped.

`TEXT` is required for every mode except `--dismiss`/`--clear` (where
it is an optional reason), and is forbidden with `--clear` — both
checked as pure arg-shape refusals before any I/O.

`-t/--topic` must resolve to exactly one topic: an exact slug, glob, or
substring that matches more than one topic is refused (`E_REFUSED`,
exit 7) listing every candidate — the PI must disambiguate with an
exact slug. A pattern matching no topic is `E_NOTFOUND` (exit 4).
`-i/--id` is an exact question id (`Q-001`; unpadded forms like `Q-1`
canonicalize the same way `umbod ask` mints ids — no glob/prefix
matching here, unlike `umbod questions --id`). **This is the opposite
resolution axis from `umbod questions -i`**, which treats an unpadded
`Q-1` as a literal prefix over the zero-padded id (selecting the
`Q-1xx` range, not `Q-001`) — see §6 `umbod questions` above,
including the empty-result hint `umbod questions` prints when padding
the pattern would have hit a real, currently-visible question. Typing
`umbod answer -i Q-1` always targets `Q-001` exactly; typing `umbod
questions -i Q-1` in a project with fewer than 100 questions returns
nothing (with a hint naming `Q-001`, unless the default open-only
`-s` filter or `-t` would hide it too).

Requires HEAD to be on the PI working branch (default `main`; see
`umbod.pi.branch`) — the same PI-signaling gate as `umbod inbox` /
`umbod priority`; invoking from a `topic/<slug>` worktree is refused.
The handler does **not** commit — like `umbod inbox`, it writes the
working-tree file only. There is no separate detection step: the next
`umbod next` (or `umbod begin-cycle`) re-evaluates `QUESTIONS.md` live,
so filling in the last open hard answer immediately makes the topic
selection-eligible again.

**Truthful transitions**: every success path prints the real `from →
to` status transition (`open`/`answered`/`dismissed`) and a matching
`{id, from, to, detail}` JSON envelope — there is no hardcoded `(open →
answered)` regardless of the question's actual prior state. The human
line composes the transition with the detail (`<from → to> — <detail>`)
rather than one replacing the other, so e.g. `--clear` names what it
did (`cleared dismissal`, plus the revealed answer when there was one)
alongside the transition, not instead of it.

**Flags**:
- `-t, --topic <PATTERN>`: topic pattern; must resolve to exactly one topic.
- `-i, --id <ID>`: exact question id (e.g. `Q-001`).
- `--replace`: overwrite an existing answer entirely (mutually exclusive with `--add`/`--dismiss`/`--clear`).
- `--add`: append to an existing answer (mutually exclusive with `--replace`/`--dismiss`/`--clear`).
- `--dismiss`: dismiss the question, PI tombstone (mutually exclusive with `--replace`/`--add`/`--clear`).
- `--clear`: clear the dismissal tombstone if present, else the answer (mutually exclusive with the other three).
- `[TEXT]`: answer/reason text; required unless `--dismiss`/`--clear`; forbidden with `--clear`.

**Exit codes**:
- 0: mutation applied.
- 2 (argument parser): two mode flags passed together (`--replace` +
  `--add`, etc.) — clap's `ArgGroup` rejects this before the handler
  runs (usage error, not an `UmbodError` variant).
- 4 (`E_NOTFOUND`): `-t` pattern matches no topic, or `-i` names a
  question id absent from `QUESTIONS.md`.
- 7 (`E_REFUSED`): `-t` pattern is ambiguous (matches more than one
  topic; every candidate listed); question already answered (fill
  mode; hint names `--replace`/`--add`); `--replace` with no existing
  answer to replace; `--add` with no existing answer to append to;
  question already dismissed (`--dismiss`); nothing to clear
  (`--clear`); or HEAD is not on the PI working branch.
- 8 (`E_ARGUMENT`): `TEXT` missing outside `--dismiss`/`--clear`, or
  supplied alongside `--clear` — pure arg-shape checks run before any
  I/O.
- 2 (`E_SCHEMA`): `QUESTIONS.md` is malformed (missing `*answer:*`
  line, duplicate id, …); the message names the file and the parser's
  fault.
- 6 (`E_IO`): I/O failure writing `QUESTIONS.md`.

**Examples**:

    $ umbod answer -t demo-topic -i Q-001 "1 nM to 10 uM, log-spaced"
    ▏ answer Q-001 in demo-topic: open → answered — answer recorded

    $ umbod answer -t demo-topic -i Q-001 "additionally verified against the 2024 reference panel" --add
    ▏ append Q-001 in demo-topic: answered → answered — answer appended

    $ umbod answer -t demo-topic -i Q-001 "0.5 nM to 10 uM, log-spaced (corrected lower bound)" --replace
    ▏ replace Q-001 in demo-topic: answered → answered — answer overwritten

    $ umbod answer -t demo-topic -i Q-002 --dismiss
    ▏ dismiss Q-002 in demo-topic: open → dismissed — dismissed by PI: Question was dismissed by the PI on <date>. Last cycle prior to dismissal was: (none)

    $ umbod answer -t demo-topic -i Q-002 --clear
    ▏ clear Q-002 in demo-topic: dismissed → open — cleared dismissal

    $ umbod answer -t demo-topic -i Q-003 --clear
    ▏ clear Q-003 in demo-topic: dismissed → answered — cleared dismissal; revealed existing answer: yes, page on-call above a 5 percent failure rate — PI, <date>

    $ umbod answer -t demo -i Q-001 x
    ▏ error[E_REFUSED]: `demo` matches ["demo-topic", "demo-topic-two"] — ambiguous, use an exact slug

**See also**: `../../../references/folder-spec.md` §6 (QUESTIONS format,
`*dismissed:*` tombstone), `umbod questions` (above, the read-only
dashboard), `umbod ask --revise`/`--withdraw` (the agent-side
self-correction counterpart).

---

## 7. LLM cycle

Step 0 of the per-cycle script — topic selection — is `umbod next`,
documented under §5 (PI read) since it is a Shared, read-only command
useful to both sides. This section covers the remaining steps the LLM
drives after `next` has named a topic: `diff` (inspect PI edits since
the last cycle), `begin-cycle` (open the cycle and check out
`topic/<slug>`), `finish-cycle` (atomic close), and `abort-cycle`
(discard an open cycle). There is no longer a dedicated command that combines
selection with a manifest print — `umbod next` selects (read-only) and
`umbod begin-cycle` prints the manifest paths once the cycle actually
opens (see below).

### `umbod diff` — diff PI edits across cycles

**Audience**: LLM

**Synopsis**: `umbod diff <topic> [--from <N>] [--to <N>]`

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

    $ umbod diff crp-structure-function --from 0
    → PI-file diff: topic=`crp-structure-function` from=cycle-000 to=current
    INBOX.md
    -# Inbox
    -
    -N-001
    -<timestamp>
    -please prioritise the migration path
    -start with the read path
    -
    -N-002
    -<timestamp>
    -context: the migration touches the auth service too
    -
    -N-003
    -<timestamp>
    -context: coordinate with the platform team before cutover
    -
    -N-004
    -<timestamp>
    -context: freeze window starts the Friday after next
    -
    +# Inbox
    +

    QUESTIONS.md
    -# Questions
    +# Questions
    +
    +## Q-001 Concentration range for the binding assay?
    +*asked: cycle-000*
    +*priority: soft*
    +*answer:*
    +
    +## Q-002 ~~Revised: does the disulfide pattern match the canonical knot motif?~~
    +*asked: cycle-000*
    +*priority: hard*
    +*dismissed: Question was withdrawn by the agent on <date>. Last cycle prior to withdrawal was: cycle-000 — agent, <date>*
    +*answer:*
    +
    +## Q-003 another soft question mid-cycle
    +*asked: cycle-000*
    +*priority: soft*
    +*answer:*
    +

    STATUS.md
    ----
    -topic: crp-structure-function
    -state: active
    -priority: high
    -review_cadence: per-cycle
    -stall_threshold: 3
    -proposed_resolution: false
    ----
    -crp-structure-function: scaffold topic — fill in INTENT.md with the brief.
    +---
    +topic: crp-structure-function
    +state: needs-pi-review
    +priority: high
    +review_cadence: per-cycle
    +stall_threshold: 3
    +proposed_resolution: false
    +---
    +crp-structure-function: scaffold topic — fill in INTENT.md with the brief.

**See also**: `../../../references/cycle-protocol.md` §3 (manifest item 9), `../../../references/git-discipline.md`
§5 (snapshot ref namespace).

### `umbod begin-cycle` — open a new cycle

**Audience**: LLM

**Synopsis**: `umbod begin-cycle <topic> [--resume] [--abort-prior]`

**Behavior**: Step 2 of the cycle script. Checks out `topic/<slug>` if
HEAD is not already there (refusing if the tracked working tree is
dirty or `topic/<slug>` is checked out in another worktree), then runs the cycle-boundary merge sync as before: merges the PI working branch into
`topic/<slug>` via the shared `--no-ff` helper (`git_ops::merge_no_ff`)
with the fast-forward path enabled, so PI activity that landed on the PI
working branch since the last cycle is visible to the worker as soon as
the cycle opens. Fast-forwards and merge commits emit a one-line stderr
advisory; a no-op (PI working branch unchanged) continues silently; a true content conflict
refuses with `E_CONFLICT` and a diagnostic naming the offending paths
(neither branch is moved). When HEAD is already on `topic/<slug>` and the
sync would rewrite the working tree, the sync refuses with `E_REFUSED` if the
tracked tree has uncommitted changes; the new tree is checked out before the
branch ref moves, so uncommitted tracked edits are never overwritten. A
fresh cycle is gated on the same eligibility `umbod next` applies: the
topic's STATUS, re-read after the checkout and sync, must be `active` or
`pi-reviewed`, and no hard question may be open (a `*priority: hard*`
question, or a legacy one without a priority line, with an empty
`*answer:*` block; open soft questions never refuse). A topic in
`needs-pi-review`, `paused`, `stalled`, `closed` or legacy `blocked`, or
one with open hard questions, is refused with `E_REFUSED`; the diagnostic
names the state, or the open hard-question ids, and nothing else. The gate
runs before any cycle directory, WORKLOG, snapshot ref or STATUS write, and
before `--abort-prior` discards an open cycle, but after the checkout and
sync, which may already have happened. `--resume` of an open cycle is not
gated, so a cycle left behind by an interrupted `finish-cycle`, or one in
which `umbod ask --hard` raised a hard question, can still be continued.
The step then captures the live PI files into
`refs/umbod/snapshots/<topic>/<NNN>`; creates `cycles/cycle-NNN/`;
records the cycle's start. If the topic was `pi-reviewed` (the PI ran
`umbod ack`), begin-cycle consumes that input and flips the state back to
`active` — the snapshot baseline records the `pi-reviewed` STATUS, and the
flip to `active` is committed immediately (`chore(<slug>): consume pi-reviewed`)
so it survives a `git checkout -- STATUS.md`. If a prior cycle dir exists without a tag
(open: no close commit and no tag), refuses unless `--resume` (continue
writing into it) or `--abort-prior` (delete it and start fresh) is
passed. A finalized cycle is never open: a cycle with a tag, or with
HANDOFF.md and ARTIFACTS.md committed alongside a `close cycle-NNN`
commit, is left untouched even when its tag is absent (tags are not
pushed by default). With no open cycle, `--resume` and `--abort-prior`
are no-ops and a fresh cycle opens.

Finally, prints the cycle number, the `topic/<slug>` branch, the cycle
dir, and the **manifest paths** — the four PI files, in read order —
for the LLM to consume during the cycle. This manifest print is what
the now-removed `wake` command used to emit at selection time; it now
happens here, at cycle-open time, once a topic is actually committed to.

**Flags**:
- `--resume`: continue writing into the open cycle directory instead of starting fresh; skips the eligibility gate.
- `--abort-prior`: delete the open cycle directory before starting; refused for finalized cycles.

**Exit codes**:
- 0: cycle opened.
- 3 (`E_CONFLICT`): the cycle-boundary PI-working-branch-into-topic sync
  produced a content conflict the helper could not auto-resolve. Diagnostic
  on stderr names the offending paths; neither branch is moved.
- 4 (`E_NOTFOUND`): topic not found.
- 7 (`E_REFUSED`): the tracked working tree has uncommitted changes, either
  when switching to `topic/<slug>` or, with HEAD already on it, when the
  PI-branch sync would rewrite tracked files (the diagnostic lists the dirty
  paths; nothing is moved or overwritten); `topic/<slug>` does not exist;
  `topic/<slug>` is checked out in another worktree (the diagnostic names
  that worktree's path); an open cycle was detected without
  `--resume`/`--abort-prior`; or a fresh cycle was refused by the
  eligibility gate (topic not `active`/`pi-reviewed`, or open hard
  questions).

**Examples**:

    $ umbod begin-cycle crp-structure-function
    ▏ begin-cycle topic crp-structure-function: cycle-000
      branch: topic/crp-structure-function
      cycle dir: __threads__/crp-structure-function/cycles/cycle-000
      manifest:
        - __threads__/crp-structure-function/STATUS.md
        - __threads__/crp-structure-function/INTENT.md
        - __threads__/crp-structure-function/QUESTIONS.md
        - __threads__/crp-structure-function/INBOX.md

**See also**: `../../../references/cycle-protocol.md` §4 (Step 2), `../../../references/folder-spec.md` §6
(open-Q hard-block), `../../../references/git-discipline.md` §5 (snapshot ref).

### `umbod finish-cycle` — finish a cycle atomically

**Audience**: LLM

**Synopsis**:

    umbod finish-cycle <topic> \
      --outcome <open|proposed-resolution|blocked-on-questions|escalated> \
      --next-decision "<text>" \
      --artifacts <path,path,...> \
      --roadmap-refs <ref,ref,...> \
      [--escalation-reason "<text>"] \
      [--no-tag]

**Behavior**: Step 5 of the cycle script. Performs, in one atomic
transaction: **L3 honesty-contract gate** (refuses on any untraced,
non-gitignored file in the working tree — see Exit codes below); refuses
if `cycles/cycle-NNN/WORKLOG.md` — created writable by `begin-cycle` and
edited in place by the agent through the cycle — was never authored;
seals `WORKLOG.md` (read-only + hash) and writes
`cycles/cycle-NNN/{HANDOFF, ARTIFACTS}.md`; updates `STATUS.md` per the
cadence policy
(`per-cycle` → `needs-pi-review`, `on-milestones` → stay `active`);
optionally updates `__roadmap__/` via the `dirtree-rdm` integration;
emits the boundary commit `chore(<slug>): close cycle-NNN`; tags
`cycle/<slug>/NNN`; merges topic back to the PI working branch (default
`main`; see `umbod.pi.branch`) via the shared `--no-ff` helper
(`git_ops::merge_no_ff` with the fast-forward path disabled) so every
closed cycle — regardless of outcome (`open`, `proposed-resolution`,
`blocked-on-questions`, `escalated`) — folds into the PI working branch
as one inspectable merge commit. As its final step, finish-cycle then
checks the PI working branch back out — best-effort: a dirty tracked
working tree, a branch that fails to resolve, or a failed checkout for
any other reason is not treated as a command failure. Instead finish-cycle
emits one `umbod: warning:` line stating where HEAD is and which branch it
was expected on, and still exits 0, because the cycle is already complete by that point (the
close commit, tag, and merge-back have all landed). The LLM does not stage
the boundary commit by hand — but it MUST commit its own intra-cycle
work before invoking this command (the L3 gate refuses otherwise).
The agent must also dispatch the verifier sub-agent (per
`../../../references/verifier-mandate.md`) before invoking.

**Repeated runs.** `finish-cycle` takes the per-topic cycle lock first,
then classifies the latest cycle from git facts (tag, committed
`HANDOFF.md`/`ARTIFACTS.md`, close commit, cycle hash ref) — never from the
tag alone, since a clone made without tags has no tag for a finished cycle.
Only an open cycle is written. A cycle that is already finalized is never
rewritten: `HANDOFF.md`, `ARTIFACTS.md` and `WORKLOG.md` stay byte- and
mode-identical, `STATUS.md` is not read for rewriting, and the L3 gate is not
run. A second `finish-cycle` on it performs only what the first run left
undone, in the first run's order: it creates `cycle/<topic>/NNN` at the
close commit when the tag is missing (unless `--no-tag`), persists the
stall-counter value the first run staged but had not yet written, and
merges the close commit into the PI working branch (a no-op when that
branch already contains it). The close commit is merged by OID, so the
`topic/<slug>` branch need not exist. The outcome, state and `tagged` it
reports are read from `HANDOFF.md`, `STATUS.md` and the tag lookup, not from
`--outcome` or `--no-tag`; a differing `--outcome` is noted on stderr and not
applied. When nothing was left to do the output says `already finalized`
and the JSON `already_finalized` field is `true`. A cycle whose
`HANDOFF.md`/`ARTIFACTS.md` are committed with no close commit, tag or hash
ref, or whose verdict rests on a hash ref or a dangling tag without a close
commit, is refused with exit 7 and left untouched.

The stall counter is persisted only after the cycle is closed (after the
tag, or after the close commit with `--no-tag`): it is staged in
`.umbod/counter.pending` before the close commit, so a failed close commit
that is run again counts the cycle once.

After a merge-back conflict the close commit and cycle tag remain on
`topic/<slug>`, the PI working branch is untouched, and HEAD stays on
`topic/<slug>` exactly where `begin-cycle` left it, since the realignment
described above only runs on a successful merge-back.

**Flags**:
- `-o, --outcome <…>`: required; one of `open`, `proposed-resolution`,
  `blocked-on-questions`, `escalated`.
- `-n, --next-decision <text>`: concise next-cycle decision pointer for HANDOFF.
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
- `--escalation-reason <text>`: required when `--outcome escalated`; rejected otherwise.
- `--no-tag`: skip stamping the `cycle/<topic>/NNN` tag (rare).

**Exit codes**:
- 0: cycle finalized; tag created (unless `--no-tag`); merge-back to
  the PI working branch committed (or was a no-op when the PI working
  branch already saw the cycle); HEAD checked back out onto the PI
  working branch, best-effort — a blocked or failed checkout only
  emits a stderr warning stating where HEAD is and which branch it was
  expected on, it does not change this exit code.
- 3 (`E_CONFLICT`): the boundary commit raced another writer, OR the
  cycle-boundary topic-back-to-PI-working-branch merge-back refused on a
  content conflict. In the latter case the close commit + cycle tag remain
  on `topic/<slug>` and the PI working branch is untouched; the diagnostic
  names the conflicting paths, the close commit OID and the PI working
  branch tip OID.
- 4 (`E_NOTFOUND`): topic not found, or no cycle directory exists for it.
- 7 (`E_REFUSED`): outcome inconsistent with state (e.g.
  `--outcome escalated` without `--escalation-reason`; pre-commit hook
  refused), OR the PI working branch is checked out in another worktree
  (the diagnostic names that worktree's path; checked before anything is
  written, on a re-run too, so no `HANDOFF.md`/`ARTIFACTS.md` is created
  and no ref moves), OR the L3 honesty-contract gate refused on untraced
  working-tree state (diagnostic on stderr names up to 10 offending
  paths; only gitignored paths are exempt), OR `cycles/cycle-NNN/WORKLOG.md`
  is unauthored — still byte-identical to the `begin-cycle` template, or
  empty/whitespace-only, OR the latest cycle is committed-unsealed (its
  `HANDOFF.md`/`ARTIFACTS.md` are in HEAD, with no close commit, tag or hash
  ref) or finalized with no close commit to complete from (the diagnostic
  states which, and names the absent tag).
- 2 (argument parser): unknown `--outcome` value or malformed flag set. Rejected
  before any handler runs, so this is not `E_SCHEMA` despite sharing the exit code —
  see §3.

**Examples**:

    $ umbod finish-cycle crp-structure-function \
        --outcome open \
        --next-decision "scan literature for canonical knot variants" \
        --artifacts __reports__/crp-structure-function/r01-knowledge.md
    ▏ finish-cycle topic crp-structure-function: cycle-000 outcome=Open state=needs-pi-review
      stall counter: 1, tagged: true

**See also**: `../../../references/cycle-protocol.md` §7 (Step 5), `../../../references/honesty-contract.md`
§4 (outcome discipline) and §5 (escalation triggers),
`../../../references/verifier-mandate.md` (verifier dispatched before this call),
`../../../references/git-discipline.md` §4 (boundary commit + tag).

### `umbod abort-cycle` — discard a partially-written cycle

**Audience**: LLM

**Synopsis**: `umbod abort-cycle <topic>`

**Behavior**: Removes `cycles/cycle-NNN/` for the most recent cycle when
it is open (no close commit, no tag). Only the directory is removed; the
snapshot ref `refs/umbod/snapshots/<topic>/<NNN>` is not touched.
Refuses when the cycle is finalized or committed-unsealed — judged from
git facts, not from the tag alone, so a finished cycle in a clone made
without tags is refused too. The refusal names the cycle, the close
commit and the tag. The next `begin-cycle` reuses the same NNN.

**Flags**: none.

**Exit codes**:
- 0: aborted.
- 4 (`E_NOTFOUND`): topic not found.
  (No cycle directory is not an error: `abort-cycle` reports it and exits 0.)
- 7 (`E_REFUSED`): the cycle is finalized (its tag exists, or its
  HANDOFF.md and ARTIFACTS.md are committed with a close commit) or
  committed-unsealed (committed with no close commit) — refuse rather
  than violate immutability.

**Examples**:

    $ umbod abort-cycle crp-structure-function
    ▏ abort-cycle topic crp-structure-function: cycle-001 discarded (__threads__/crp-structure-function/cycles/cycle-001)

**See also**: `../../../references/git-discipline.md` §4 (immutability), `../../../references/cycle-protocol.md` §4.

---

## 8. LLM signaling

### `umbod ask` — create, revise, or withdraw a question

**Audience**: LLM

**Synopsis**:

    # create (default)
    umbod ask [-t <topic-pattern>] "<question>" [--hard | --priority hard|soft]
    # revise (agent edits its own open question in place)
    umbod ask [-t <topic-pattern>] --revise -i <Q-NNN> ["<new prompt>"] [--priority hard|soft]
    # withdraw (agent retracts its own open question)
    umbod ask [-t <topic-pattern>] --withdraw -i <Q-NNN> ["<reason>"]

**Behavior**: Three modes, dispatched on `--revise`/`--withdraw`:

**Create (default, neither flag set)**: atomic append to `QUESTIONS.md`
with an auto-incremented `Q-NNN` ID. Writes the `*asked: cycle-NNN*`
line, a `*priority: <soft|hard>*` line, and an empty `*answer:*` block
per the schema. `TEXT` is required. `-i/--id` is rejected in this mode
(clap: `-i` `requires` one of `--revise`/`--withdraw`). The LLM never
hand-edits `QUESTIONS.md` in any mode — that makes the auto-increment
race-prone and breaks the open-iff-empty detector.

Default priority is **soft**: the question is logged for PI review
without halting the cycle — the topic stays `active`/`pi-reviewed`,
surfacing the open question in `umbod questions` while the LLM
continues producing the work it can complete without the answer.
`--hard` (shorthand for `--priority hard`) opts into the blocking
semantic: the topic becomes **derived-blocked** — the next `umbod next`
excludes it from selection (reason `` blocked: N open hard
question(s) ``), and `umbod show`/`umbod questions` render it with the
`blocked` accent. Use this when the cycle genuinely cannot proceed
without the answer — the same situation `--outcome
blocked-on-questions` covers at end-of-cycle.

**Blocked-ness is never persisted.** `STATUS.md`'s `state:` field stays
whatever it was; nothing writes `state: blocked` any more. Every
consumer (`umbod next`'s eligibility check, `umbod show`, `umbod
questions`) instead *derives* it at read/evaluation time from
`count_open_hard_questions` applied to the live `QUESTIONS.md` — a
topic stops being derived-blocked the instant its last open hard
question is answered, dismissed, or withdrawn; there is no PI "unblock"
verb. Soft open questions never contribute to the derived count.

**Revise (`--revise -i <Q-NNN>`)**: edits the prompt and/or priority of
an existing question the agent asked, in place — no new Q-ID, no
history entry, the section is rewritten. `TEXT` (if given) replaces the
prompt; `--priority` (if given) replaces the priority; at least one of
the two is required — `--revise` with neither `TEXT` nor `--priority`
is refused (`E_REFUSED`: "requested no change (no prompt or priority
given); pass TEXT and/or --priority"), not the silent no-op success
earlier v0.8.x builds reported. Also refused on a question that is not
currently `open` (`E_REFUSED`) — revising an answered or dismissed
record would retroactively rewrite a settled question; the not-open
check runs first, so a no-op revise on a non-open question reports the
status refusal, not the no-change one. Use this for the agent's own
self-correction path when new information changes what it should have
asked, without minting a duplicate Q-ID.

**Withdraw (`--withdraw -i <Q-NNN>`)**: the agent's own retraction of a
question it asked, distinct from the PI's `umbod answer --dismiss`. `TEXT`
(if given) is the withdrawal reason; omitted, it auto-fills `"Question
was withdrawn by the agent on <date>. Last cycle prior to withdrawal
was: cycle-NNN"` (or `(none)`). Writes the same `*dismissed:*` tombstone
`umbod answer --dismiss` writes, but with actor `agent` instead of `PI`
(`../../../references/folder-spec.md` §6) — the tombstone's signature
suffix is how a reader tells a PI dismissal apart from an agent
withdrawal. Refused on a question that is not currently `open`
(`E_REFUSED`) — an agent withdraws its own still-open question, it does
not override an already-answered or already-dismissed record. No
branch gate: unlike every PI-signaling command, `--withdraw` (and every
other `ask` mode) runs mid-cycle on `topic/<slug>`, not the PI working
branch.

**`-t/--topic` is optional in every mode.** Omit it to infer the topic
from a `topic/<slug>` HEAD checkout — the common case mid-cycle, where
the agent is already on its own topic branch. Inference never guesses:
a HEAD that is not on a `topic/*` branch is a hard error (`E_ARGUMENT`)
demanding `-t` explicitly; it never silently falls back to some other
topic. When `-t` is given, it resolves as a pattern (exact slug, glob,
or substring) via the same matcher `umbod answer` uses — a match on
more than one topic is refused (`E_REFUSED`, exit 7 — the same
refusal `umbod answer`'s ambiguous-pattern case returns) listing
every candidate.

**Backward compatibility**: a `QUESTIONS.md` authored before the
priority field existed is parsed as all-hard, so the original blocking
semantic is preserved verbatim on upgrade. Unknown `*priority:*` labels
also fall back to `hard` so a typo cannot silently demote a blocking
question.

**Retired**: the old positional form `umbod ask <topic> "<question>"`
no longer exists — `<topic>` is not a positional argument on the
current CLI; there is exactly one positional slot (`TEXT`). Typing the
old two-argument form errors outright (`unexpected argument`, clap
usage error, exit 2), since a second positional has nowhere to bind.
**The one-argument mistake is the dangerous case**: `umbod ask <topic>`
with no `-t` and no quoted question binds `<topic>` to `TEXT` instead —
it does not error, it silently mints a real question whose prompt is
the topic slug, against whatever topic HEAD infers to. Always pass
`-t/--topic <topic>` explicitly (or rely on HEAD inference and pass
only the quoted question text).

**Flags**:
- `-t, --topic <PATTERN>`: topic slug or pattern; omit to infer from a `topic/<slug>` HEAD checkout.
- `-i, --id <Q-NNN>`: target an existing question; required by
  `--revise`/`--withdraw`, rejected in create mode. Exact id
  (canonicalizes `Q-1` → `Q-001`, same as `umbod answer`) — never a
  glob/prefix pattern, unlike `umbod questions -i`.
- `--hard`: shorthand for `--priority hard` on create; invalid with `--withdraw`.
- `--revise`: revise mode (requires `-i`); mutually exclusive with `--withdraw`.
- `--withdraw`: withdraw mode (requires `-i`); mutually exclusive with `--revise`.
- `--priority <hard|soft>`: explicit priority for create/`--revise`; invalid with `--withdraw`.
- `[TEXT]`: question text (create, required), revised prompt (`--revise`, optional), or withdrawal reason (`--withdraw`, optional — auto-fills when omitted).

**Exit codes**:
- 0: question created, revised, or withdrawn.
- 4 (`E_NOTFOUND`): `-t` pattern matches no topic; or `-i` names a
  question id absent from `QUESTIONS.md`; or HEAD is inferred to a
  `topic/<slug>` branch whose `<slug>` no longer exists under
  `__threads__/`.
- 7 (`E_REFUSED`): `-t` pattern is ambiguous (every candidate listed);
  or `--revise`/`--withdraw` target is not currently `open` (message
  names the current status); or `--revise` on an open question with
  neither `TEXT` nor `--priority` given ("requested no change" — the
  not-open check takes priority when both would apply).
- 8 (`E_ARGUMENT`): `-t` omitted and HEAD is not on a `topic/<slug>`
  branch.
- 2 (argument parser): `-i` without `--revise`/`--withdraw`; `--hard`
  or `--priority` combined with `--withdraw`; both `--revise` and
  `--withdraw` set; or `TEXT` missing in create mode — clap rejects all
  of these before the handler runs (usage error, not an `UmbodError`
  variant).

**Examples**:

    $ umbod ask -t crp-structure-function "Concentration range for the binding assay?"
    ▏ ask topic crp-structure-function: Q-001 (soft) appended

    $ umbod ask -t crp-structure-function "Is the disulfide pattern even correct?" --hard
    ▏ ask topic crp-structure-function: Q-002 (hard) appended

    $ umbod ask "another soft question mid-cycle"
    ▏ ask topic crp-structure-function: Q-003 (soft) appended

    $ umbod ask --revise -i Q-002 "Revised: does the disulfide pattern match the canonical knot motif?"
    ▏ revise question Q-002 in topic crp-structure-function: open → open — revised: prompt

    $ umbod ask --withdraw -i Q-002
    ▏ withdraw question Q-002 in topic crp-structure-function: open → dismissed — dismissed by agent: Question was withdrawn by the agent on <date>. Last cycle prior to withdrawal was: cycle-000

**See also**: `../../../references/folder-spec.md` §6 (QUESTIONS
format, including the `*dismissed:*` tombstone written by `--withdraw`),
`../../../references/cycle-protocol.md` §5 (decide-step usage),
`../../../references/honesty-contract.md` §6 (operational test for soft
vs hard), `umbod answer` (above, the PI-facing mutation verb and the
`--dismiss` counterpart to `--withdraw`).

### `umbod inbox-ack` — acknowledge consumed INBOX items

**Audience**: LLM

**Synopsis**:

    umbod inbox-ack <topic> --items <id> <id> [<id> ...]
    umbod inbox-ack <topic> --items <id>,<id>[,<id>,...]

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
- `--items <id>...`: INBOX items to clear. Accepts space-separated
  values or a single comma-separated value. Each item is either the
  entry's 64-hex `id` from `umbod show --json` or its `N-NNN` key.
  Agents should pass the `id`: it is a content hash, so it is refused
  if the entry changed since it was read. A key is accepted without
  that check, as a convenience for humans. Legacy unkeyed entries are
  ackable by `id` only. An entry named twice is archived once.

**Exit codes**:
- 0: items cleared.
- 4 (`E_NOTFOUND`): topic not found, or one of the named items matches
  no current entry. Ids are content hashes, so an entry that changed
  since you read it is indistinguishable from one that never existed —
  both report as not-found. Any unmatched item refuses the whole ack:
  nothing is archived and `INBOX.md` is left untouched.

**Examples**:

    $ umbod inbox-ack crp-structure-function --items i1 i2
    ▏ inbox-ack topic crp-structure-function: 2 entries archived to `__threads__/crp-structure-function/cycles/cycle-000/INBOX-consumed.md` (cycle-000). [commit <sha>]

    $ umbod inbox-ack crp-structure-function --items i3,i4
    ▏ inbox-ack topic crp-structure-function: 2 entries archived to `__threads__/crp-structure-function/cycles/cycle-000/INBOX-consumed.md` (cycle-000). [commit <sha>]

**See also**: `../../../references/folder-spec.md` §7 (INBOX two-phase ack model),
`../../../references/cycle-protocol.md` §5 (decide step).

---

## 9. Projects

All three commands here read the **cross-project registry**
(`~/.config/umbod/projects.toml`). `project` and `discover` act on the
registry alone, never on a single project's `__threads__/`, and never
consult `--directory`/`--project` (§2) — they are how those two flags'
`--project NAME` lookup gets populated in the first place. `list`
additionally reads (never writes) each registered project's own
`__threads__/` and consults `--directory`/`--project`/cwd, but only to
decide the `(here)` marker — an explicit `--project`/`--directory`
that fails to resolve is an error as everywhere else, while a cwd that
is simply not a registered project just means no row is marked (see
`umbod list` below). Resolution
order for the registry's own location: 1. `$UMBOD_CONFIG_DIR` (test/CI
escape hatch, taken verbatim), 2. `$XDG_CONFIG_HOME/umbod`, 3.
`<home>/.config/umbod` — the XDG default, used even on macOS
(deliberately **not** `~/Library/Application Support`). A missing
`projects.toml` is not an error: every command here treats it as an
empty registry.

### `umbod list` — cross-project dashboard

**Audience**: Shared

**Synopsis**: `umbod list`

**Behavior**: The top rung of the `list` → `status` → `show` zoom
ladder: one row per registered project, sorted by name, showing its
health and how many of its topics need the PI. `status` (§5) then
zooms in to a per-topic breakdown of ONE project; `show` zooms in
further to one topic's full detail.

Columns:
- `project` — the registered name, with a `(here)` suffix on the
  project whose root is the deepest ancestor-or-self of the directory
  the global `--project`/`--directory`/cwd resolution (§2) resolves to
  for this invocation — so running from inside a project (e.g. a topic
  directory) still marks it, and a nested project wins over the one
  enclosing it. Paths are compared canonicalized, so a registered path
  reached through a symlink still matches. A cwd
  that is not inside any registered project just means no row is
  marked. An explicit `--project` naming nothing registered, or a
  `--directory` that does not exist, is a user error exactly as on
  every other command (exit 4).
- `health` — `ok`; `missing` (the registered path no longer exists);
  `not-a-project` (the path exists but has no `__threads__/`);
  `unreadable` (`__threads__/` exists but a topic's STATUS or QUESTIONS
  failed to parse). One unhealthy project never aborts the list: it
  gets its own row with `-`/`null` numeric fields and a `warn:` callout
  naming its remedy.
- `open` — count of that project's non-`closed` topics.
- `needs-you` — count of topics that need the PI: stored state
  `needs-pi-review`, `stalled`, or legacy `blocked`, OR at least one
  open question (hard or soft). `paused` and `closed` never count, and
  a topic that is BOTH `needs-pi-review` AND has an open question counts
  once, not twice. There is deliberately no `open-Qs` column here —
  questions are folded into `needs-you`; the per-state and
  per-question breakdown lives one zoom down, in `umbod --project X
  status`.
- `idle(days)` — the minimum age (in whole days, by the same PI-file
  mtime scan `status` uses) over that project's non-`closed` topics.
- `path` — the registered (resolved, absolutized) filesystem path.

`--json` carries `open_questions` and `by_state` (per-state topic
counts, including `closed`) in addition to the table's columns, for
scripts that want the finer breakdown without an extra `status` call.
For an unhealthy row every numeric/`by_state` key is still present, as
JSON `null` — never absent. Filesystem only: `list` never opens a git
repository (orphan-cycle advisories stay in `status`/`show`).

**Flags**: none besides the global flags (§2).

**Exit codes**:
- 0: the dashboard rendered, whether or not any individual registered
  project is unhealthy.
- 4 (`E_NOTFOUND`): an explicit `--project`/`--directory` does not
  resolve.
- Otherwise non-zero only if the registry file itself fails to load.

**Examples**:

    $ umbod list
    umbod list
    project       health  open  needs-you  idle(days)  path
    demo-project  ok      0     0          -           registered-projects/demo-project
    info: 1 registered project(s); 0 need you
    Zoom in: umbod --project <name> status

**See also**: `umbod status` (per-topic dashboard of ONE project),
`umbod show` (one topic's full detail), `umbod project` (registry
CRUD).

### `umbod project` — manage the cross-project registry

**Audience**: Shared

**Synopsis**: `umbod project [<name>] [--add <path> | --remove | --rename <new-name> | --reassign <path>] [--confirm]`

**Behavior**: Exactly one mode applies per invocation:

- (default, `NAME` absent) list every registered project — name and
  registered path, sorted by name.
- (default, `NAME` given, no mutating flag) show that one project's
  registered path.
- `--add <path>`: register `NAME` at `path`.
- `--remove`: unregister `NAME`.
- `--rename <new-name>`: rename `NAME` to `new-name`, leaving its
  registered path unchanged.
- `--reassign <path>`: repoint `NAME` at a new `path`, leaving its name
  unchanged.

Every mutating mode is **dry-run by default**: it computes the effect
against a scratch copy of the loaded registry via the exact same code
path the applied mutation uses, and prints what it *would* do (`would
add` / `would remove` / `would rename` / `would reassign`, warn
severity) without writing anything to disk. Passing `--confirm`
persists that same effect (`added` / `removed` / `renamed` /
`reassigned`, ok severity) via one atomic write. Because the preview and
the confirmed apply share one code path, they always agree: either both
succeed with the identical (already-absolutized) path, or both fail
with the identical error.

`NAME` (and `--rename`'s new name) must match the topic-slug alphabet
(`^[a-z][a-z0-9_-]*$`) — checked before the registry is even loaded, so
a malformed name always yields a clean `E_ARGUMENT`, never a registry
error. A relative `--add`/`--reassign` `<path>` is absolutized (never
canonicalized) against the current working directory at the time of the
call, then validated in two tiers before it is ever written to the
registry: (a) it must already exist as a directory, or the command
fails with `E_NOTFOUND`; (b) it must already look like a genuine,
already-`init`-ed umbod project — i.e. contain a `__threads__/`
subdirectory — or the command fails with `E_ARGUMENT`, naming the path
and suggesting `umbod init` there first. This means a project path can
no longer be pre-registered before `umbod init` has run in it at least
once; register (or reassign to) a path only after initializing it.

**Flags**:
- `--add <path>`: register `NAME` at `path`.
- `--remove`: unregister `NAME`.
- `--rename <new-name>`: rename `NAME` to `new-name`.
- `--reassign <path>`: repoint `NAME` at `path`.
- `--confirm`: acknowledgement gate — without it, every mutating mode
  only previews its effect.

**Exit codes**:
- 0: list/show rendered, or preview/mutation applied.
- 3 (`E_CONFLICT`): `--add`/`--rename` targeted a name that already
  exists in the registry.
- 4 (`E_NOTFOUND`): `--remove`/`--rename`/`--reassign` named a project
  that is not registered, or bare `NAME` (show) is not registered
  (message lists every currently registered name); or `--add`/
  `--reassign`'s `path` does not exist or is not a directory.
- 8 (`E_ARGUMENT`): a mutating flag was given without `NAME`,
  `NAME`/the new name failed the slug alphabet, or `--add`/
  `--reassign`'s `path` exists but is not yet a genuine umbod project
  (no `__threads__/` — run `umbod init` there first).

**Examples**:

    $ umbod project
    umbod project
    info: 0 registered project(s)
    no registered projects
    Health and attention: umbod list

    $ umbod project demo-project --add registered-projects/demo-project
    umbod project
    warn: would add `demo-project` → `registered-projects/demo-project`
      name: demo-project
      path: registered-projects/demo-project

    $ umbod project demo-project --add registered-projects/demo-project --confirm
    umbod project
    ok: added `demo-project` → `registered-projects/demo-project`
      name: demo-project
      path: registered-projects/demo-project

    $ umbod project
    umbod project
    info: 1 registered project(s)
    name          path
    demo-project  registered-projects/demo-project
    Health and attention: umbod list

    $ umbod project demo-project
    umbod project
    info: project `demo-project`
      name: demo-project
      path: registered-projects/demo-project
      state: -

    $ umbod project demo-project --reassign registered-projects/demo-project-moved --confirm
    umbod project
    ok: reassigned `demo-project` → `registered-projects/demo-project-moved`
      name: demo-project
      path: registered-projects/demo-project-moved

    $ umbod project demo-project --remove --confirm
    umbod project
    ok: removed `demo-project`
      name: demo-project
      path: registered-projects/demo-project-moved

**See also**: `umbod discover` (batch-populates this same registry).

### `umbod discover` — discover candidate project roots

**Audience**: Shared

**Synopsis**: `umbod discover <path> [-r, --recursive] [-j, --jobs <N>] [--confirm]`

**Behavior**: Scans `path` for candidate umbod project roots —
directories containing a `__threads__/` subdirectory (the same cheap
check `umbod init` establishes; deliberately not a full schema
validation, so one malformed `STATUS.md` elsewhere in the scan can never
abort it) — and previews registering each one into the cross-project
registry `umbod project` (above) manages. Without `--recursive`, only
`path` itself and its immediate child directories are examined; with
`--recursive`, the whole subtree is walked in parallel across `--jobs`
threads, skipping dot-prefixed directories and never descending into a
directory literally named `__threads__` (so a project's own topic dirs
can never surface as a separate, spurious candidate). The candidate set
found is identical regardless of `--jobs` — only wall-clock time
differs.

A candidate is skipped, with a reason, instead of queued for
registration when: its auto-derived name (its directory's basename)
fails the slug alphabet (checked first, since a bad name would make
registration itself fail); that name is already registered; its
absolute path is already registered under a different name; or an
earlier candidate in the *same* scan already claimed that name (two
discovered directories sharing a basename).

Dry-run by default (prints the candidate table with each one's
would-be action, none applied). `--confirm` registers every
non-collision candidate in one batch and saves the registry once; a
candidate that unexpectedly fails registration is demoted to a skip
(with the error as its reason) rather than aborting the whole batch, so
every sibling candidate is still processed.

While a `--recursive` scan is in flight, a live `scanning: <N> dirs,
<M> projects found` line is drawn on stderr and erased again before
the result prints — but only when stderr is an interactive terminal
and the output is human-formatted: piped/redirected stderr, `--json`,
and `--format llm` all stay at zero stderr bytes, and `--jobs` never
changes stdout's content.

**Flags**:
- `-r, --recursive`: walk the whole subtree under `path`, not just its
  immediate children.
- `-j, --jobs <N>`: number of threads for the recursive walk (ignored
  without `--recursive`). Defaults to `min(4, available CPUs)`. Must be
  between `1` and `64` (the walk is filesystem-latency bound; more
  threads buy nothing).
- `--confirm`: register every non-collision candidate (without it, only
  previews).

**Exit codes**:
- 0: scan (and, with `--confirm`, registration) completed.
- 4 (`E_NOTFOUND`): `path` does not exist or is not a directory.
- 8 (`E_ARGUMENT`): `--jobs` outside `1..=64`.

**Examples**:

    $ umbod discover scan-root
    umbod discover (dry run — pass --confirm to register)
    candidates
    name                path                          action
    demo-project-alpha  scan-root/demo-project-alpha  add (preview)

    (1 to add, 0 skipped — dry run)

    $ umbod discover scan-root --recursive
    umbod discover (dry run — pass --confirm to register)
    candidates
    name                path                                action
    demo-project-alpha  scan-root/demo-project-alpha        add (preview)
    demo-project-beta   scan-root/nested/demo-project-beta  add (preview)

    (2 to add, 0 skipped — dry run)

    $ umbod discover scan-root --recursive --confirm
    umbod discover
    candidates
    name                path                                action
    demo-project-alpha  scan-root/demo-project-alpha        added
    demo-project-beta   scan-root/nested/demo-project-beta  added

    (2 added, 0 skipped)

**See also**: `umbod project` (the registry this command populates).

---

## See also

- `../../../references/folder-spec.md` — the substrate schema this CLI enforces (STATUS,
  FSM, file roles, the eligibility/derived-blocked predicate, QUESTIONS / INBOX formats)
- `../../../references/cycle-protocol.md` — the per-cycle 6-step script that wraps `next`,
  `diff`, `begin-cycle`, `finish-cycle`
- `../../../references/git-discipline.md` — branch/worktree/tag mechanics behind `init`,
  `close`, `finish-cycle`, `begin-cycle` (snapshot refs)
- `../../../references/honesty-contract.md` — outcome discipline driving `--outcome` and
  `--escalation-reason` on `finish-cycle`
- `../../../references/verifier-mandate.md` — the verifier sub-agent the LLM dispatches
  before `finish-cycle`
