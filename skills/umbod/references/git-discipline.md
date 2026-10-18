# Git Discipline

The branching, worktree, commit, and tag conventions that make every cycle
replayable from `git` alone. This document covers what `umbod` does to the
repo. For the substrate (STATUS, FSM, file roles) see `folder-spec.md`. For
the per-cycle script see `cycle-protocol.md`. For LLM-side use-case clusters
see `umbod-patterns.md`. For canonical per-command CLI detail beyond
`umbod <cmd> --help`, see `../scripts/umbod/docs/cli.md`.

## Contents

- 1. Branch hierarchy
- 2. Branch checkout — owned by `umbod begin-cycle`
- 3. Commits within a cycle
- 4. Cycle boundary marker
- 4b. Cycle-boundary sync (`main ⇄ topic`)
- 5. Hidden snapshot refs
- 6. Compatibility with sibling skills
- See also

## 1. Branch hierarchy

Three layers, narrowest scope wins. The PI working branch (default `main`; see `umbod.pi.branch`) is never modified by an LLM
cycle directly; cycle work flows up via `--no-ff` merge so the
research-narrative history is preserved.

```mermaid
gitGraph
    commit id: "main baseline"
    branch topic/crp-structure-function
    commit id: "cycle-001 work"
    commit id: "close cycle-001" tag: "cycle/crp-structure-function/001"
    checkout main
    merge topic/crp-structure-function
    checkout topic/crp-structure-function
    commit id: "cycle-002 work"
    commit id: "close cycle-002" tag: "cycle/crp-structure-function/002"
    checkout main
    merge topic/crp-structure-function
```

| Branch | Lifetime | Created by | Merged how |
|--------|----------|------------|------------|
| `main` | permanent | repo init | receives a `--no-ff` merge from `topic/<slug>` at every cycle boundary, from `umbod finish-cycle`; this is the default PI working branch — override per repo via `git config umbod.pi.branch <branch>` |
| `topic/<slug>` | per topic, never deleted | `umbod init <slug>` (off the PI working branch, default `main`) at first `begin-cycle` | merged `--no-ff` into the PI working branch by `umbod finish-cycle`, once per closed cycle |
| `topic/<slug>/roadmap/<roadmap-slug>` | optional, per roadmap | manual or `umbod roadmap branch` when a roadmap warrants isolation (e.g., parallel leaf execution) | merged `--no-ff` back into `topic/<slug>` |

**`--no-ff` is non-negotiable.** A fast-forward erases the cycle topology;
a `--no-ff` merge keeps the cycle tags discoverable as ancestors of a
single merge commit on the PI working branch. `umbod finish-cycle` always
passes `--no-ff` on the merge-back.

## 2. Branch checkout — owned by the `umbod` CLI

**Branch checkout is owned by the `umbod` CLI, not by any external runtime.**
`umbod begin-cycle` checks out `topic/<slug>` on the way in; `umbod
finish-cycle` checks the PI working branch back out on the way out (see §4b).
When `umbod begin-cycle` is invoked, if HEAD is not already on `topic/<slug>`
it checks out that branch automatically, gating on a clean tracked working
tree — refusing with `E_REFUSED` only if staged or unstaged changes to tracked
files are present (untracked files are preserved). `umbod init` does not check
out the topic branch; `umbod close` does not remove any checkout. The PI's
main checkout carries `__threads__/<slug>/` directly — `umbod` does not
maintain any separate worktree path under the project root.

The topic branch's purpose is to isolate cycle commits in git history;
`umbod finish-cycle` merges `--no-ff` to the PI working branch (default `main`; see `umbod.pi.branch`) at each cycle boundary to fold the cycle history back into
the project narrative. Branch lifecycle is what `umbod` owns about topology;
the auto-checkout at cycle open is the bridge from wherever the agent starts
to where cycle commits must land.

```mermaid
gitGraph
    commit id: "main: scaffold topic"
    branch topic/crp-structure-function
    commit id: "cycle-001"
    commit id: "close cycle-001" tag: "cycle/crp-structure-function/001"
    checkout main
    merge topic/crp-structure-function
```

Cycle commits always land on `topic/<slug>` because `umbod begin-cycle`
ensures the checkout before any state mutation. `umbod` reasons about
branches and tags; the checkout step is an integral part of cycle open.

Responsibility split:

| Concern | Owner |
|---------|-------|
| Create `topic/<slug>` branch off the PI working branch | `umbod init` |
| Scaffold `__threads__/<slug>/` on the PI working branch and commit it | `umbod init` |
| Check out `topic/<slug>` at begin-cycle (if not already there) | `umbod begin-cycle` |
| Check the PI working branch back out after the merge-back, best-effort (warns and continues rather than failing the command if blocked) | `umbod finish-cycle` |
| Merge `topic/<slug>` `--no-ff` into the PI working branch at every cycle boundary | `umbod finish-cycle` |
| Flip the topic to `closed` (no merge, no branch deletion) | `umbod close` |
| Delete the topic branch | nobody — topic branches are never deleted, so a closed topic stays `umbod reopen`-able |

The PI never checks out a topic branch directly; they edit on the PI working
branch. Both the PI and the LLM cycle agent see the same `__threads__/<slug>/`
files because they were committed on the PI working branch and inherited by
`topic/<slug>`.

## 3. Commits within a cycle

### Commit authorship

`umbod` attributes commits to the role of the command that writes them.
PI commands (`init`, `pause`, `resume`, `reopen`, `close`, `priority`,
`ack`) resolve identity from `user.name`/`user.email`. LLM cycle commands
(`begin-cycle`, `finish-cycle`, `inbox-ack`) resolve identity from
`umbod.agent.name`/`umbod.agent.email`. The agent chain never falls back
to `user.*` — an unconfigured agent degrades to the neutral `umbod`
identity so PI authorship is never misattributed. All 10 commands accept
`--author "Name <email>"` as an override with highest precedence.

See `../scripts/umbod/docs/cli.md` ("Commit authorship") for the full
resolution precedence table and the `git config umbod.agent.*` setup
snippet. For the per-session agent identity setup incantation see
`umbod-patterns.md` §0 (Agent identity setup).

### Mid-cycle commits

Multiple commits per cycle is the norm, not the exception. A cycle that
drafts a report, adds a roadmap leaf, and updates a script will produce
three or more commits — each a self-contained, conventional-commit-shaped
unit. Every commit follows the rules of the `committing-changes` skill:

- **Format**: Conventional Commits (`<type>(<scope>): <subject>`)
- **Scope**: the topic slug, or a narrower sub-component when the change
  is genuinely scoped tighter (e.g., `crp-structure-function/active-site`)
- **Subject + body**: WHY-focused — what motivated the change, not a
  restatement of the diff

Concrete mid-cycle examples:

```
docs(crp-structure-function): add intermediate-result report v0

First-pass survey of disulfide patterns. Filing under reports/
so PI can scan before next cycle without opening WORKLOG.

---

feat(crp-structure-function): add roadmap leaf for active-site survey

Survey scope ballooned mid-cycle; promoting to its own leaf so
finish-cycle can record the right roadmap_ref.

---

fix(crp-structure-function/parser): tolerate trailing whitespace in fasta

Collaborator B's fasta exports have trailing tabs that broke the
length check. Strip on read; round-trip preserves bytes otherwise.
```

The LLM does NOT batch a cycle into one giant commit — that destroys
bisectability and obscures the narrative.

## 4. Cycle boundary marker

Every cycle ends with a single, distinguishable commit-plus-tag pair.
This is the load-bearing guarantee: `git checkout cycle/<slug>/<NNN>`
reproduces the cycle's end state byte-for-byte.

| Artifact | Form | Touches |
|----------|------|---------|
| Final commit | `chore(<slug>): close cycle-NNN` | only `__threads__/<slug>/cycles/cycle-NNN/{HANDOFF,WORKLOG,ARTIFACTS}.md` and the corresponding STATUS update |
| Lightweight tag | `cycle/<slug>/<NNN>` | points at the final commit |

`WORKLOG.md` is tracked and committed from `begin-cycle` onward — the
agent edits it in place across the cycle's mid-cycle commits, same as
any other file it touches. What the close commit stages is its final
sealed state (now read-only) alongside the freshly-written `HANDOFF.md`
and `ARTIFACTS.md`, not a first-time write.

```mermaid
flowchart LR
    M1[mid-cycle commit] --> M2[mid-cycle commit]
    M2 --> M3[...]
    M3 --> CB["chore(slug): close cycle-NNN"]
    CB --> TAG["tag: cycle/slug/NNN"]
```

Both are required. The commit alone is not enough — without the tag, the
cycle boundary is not discoverable by `git tag --list 'cycle/*'` or by
the replay machinery. The tag alone is not enough either —
the dedicated `chore` commit is what guarantees the cycle dir is
self-contained at that exact tree state, with no other unrelated changes
mixed in.

`umbod finish-cycle` writes both atomically: stage cycle files → commit →
tag. The LLM never invokes `git commit` or `git tag` by hand for the
boundary marker.

## 4b. Cycle-boundary sync (`main ⇄ topic`)

`main` here is the PI working branch (default `main`; configurable per repo
via `git config umbod.pi.branch <branch>`). Cycles synchronize at their
boundaries, symmetrically: `umbod begin-cycle` merges `<pi-branch> into
topic/<slug>` before opening the cycle dir, and `umbod finish-cycle` merges
`topic back to <pi-branch>` after the close commit + tag are stamped. Together these two steps guarantee
every closed cycle propagates to `<pi-branch>` and every cycle the worker
opens sees the freshest PI activity. Both call into the single shared
`--no-ff` helper (`git_ops::merge_no_ff`), so the `--no-ff` discipline
is one implementation, not two.

| Boundary | Direction | Helper options | Outcome on `<pi-branch>`/`topic` |
|----------|-----------|----------------|---------------------------|
| `umbod begin-cycle` | `<pi-branch> → topic/<slug>` | `ff_when_possible: true` | fast-forward when topic was strictly behind; merge commit on `topic` when divergent; no-op when `<pi-branch>` unchanged |
| `umbod finish-cycle` | `topic/<slug> → <pi-branch>` | `ff_when_possible: false` | always a 2-parent merge commit on `<pi-branch>` — never a fast-forward, so each cycle is one inspectable merge in `<pi-branch>`'s log |

**Refuse-on-conflict, no auto-resolution.** Both steps surface true
content conflicts as `UmbodError::Conflict` (`E_CONFLICT == 3`) with a
diagnostic naming the conflicting paths. `finish-cycle` also names the
close commit and the PI working branch tip by OID. The close
commit and cycle tag remain on `topic` while the conflict is
outstanding, so the PI working branch is never left in a half-merged state.

**Repeated `finish-cycle` runs complete the transaction.** `finish-cycle`
takes the cycle lock, then asks git what state the latest cycle is in
(`cycles::cycle_seal`): `Open`, `Finalized` (tag, or committed
`HANDOFF.md`/`ARTIFACTS.md` plus a close commit or hash ref) or
`CommittedUnsealed`. Only an `Open` cycle is written. On a `Finalized`
cycle a later run never rewrites the triple or `STATUS.md` and skips the
L3 gate and the close commit; it does only what the earlier run left
undone, in the same order: create the tag at the close commit (unless
`--no-tag`), persist the staged stall-counter value, merge the close
commit into the PI working branch. It reports the outcome and state read
from `HANDOFF.md` and `STATUS.md` and `tagged` from the tag lookup, and
says `already finalized` when nothing was left. This covers a failed tag
step, a merge-back conflict the PI has since resolved on the PI working
branch, and a clone made without tags. A `CommittedUnsealed` cycle is
refused and left untouched.

```mermaid
sequenceDiagram
    participant PI as PI on main
    participant Worker as Worker on topic/<slug>
    PI->>PI: edit PI files, commit on main
    Worker->>Worker: umbod begin-cycle (merge main into topic)
    Worker->>Worker: cycle work + commits
    Worker->>Worker: umbod finish-cycle (close commit + tag, merge topic back to main)
    Worker->>Worker: finish-cycle checks main back out (best-effort); cycle visible as merge
```

## 5. Hidden snapshot refs

`umbod begin-cycle` captures the live PI files — `INTENT.md`, `INBOX.md`,
`QUESTIONS.md`, `STATUS.md` — into a tree-only commit at the ref
`refs/umbod/snapshots/<slug>/<NNN>`. This same cycle's `umbod
finish-cycle` content-hashes the live files against this snapshot to
classify PI activity for the stall counter (per `folder-spec.md` §5);
`umbod diff` reads the same snapshot to produce the PI-edit diff for the
next cycle's manifest.

Why a separate ref namespace:

| Property | Mechanism | Why it matters |
|----------|-----------|----------------|
| Out of `git log` | refs live under `refs/umbod/`, not `refs/heads/` or `refs/tags/` | snapshots don't pollute the narrative history a stakeholder reads |
| Reachable for `umbod diff` | `git diff <snap-N> <snap-N+1>` reads both refs, produces PI-edit diff for the cycle-start manifest | precise diffs supersede mtime guesses on sync-mounted drives |
| Persistent across topic branch switches | refs live in the bare `.git/`, not tied to any particular checkout | survives a `git checkout` to a different branch, and survives `umbod close` of a topic that may be `umbod reopen`'d later |

**`git gc` warning.** Snapshot commits are reachable only via the
`refs/umbod/` namespace. Default `git gc` keeps them, but an aggressive
`git gc --prune=now --expire-unreachable=now` invoked outside normal flow
could prune unreachable parents during reflog rotation. Pin the namespace:

```bash
git config gc.reflogExpireUnreachable.refs/umbod/snapshots never
```

`umbod init` sets this automatically. If a future tooling decision
diverges, recovery is via `git for-each-ref refs/umbod/snapshots` against
a pre-prune backup; treat the config as the durable contract.

## 6. Compatibility with sibling skills

`umbod` adds branching, worktree, and tag conventions on top of
the existing skill stack. It does NOT modify any sibling skill.

| Skill | Overlap | Resolution |
|-------|---------|------------|
| `managing-roadmaps` | silent on branching — owns `__roadmap__/` content, not git topology | no conflict; `topic/<slug>/roadmap/<r>` is a `umbod` invention layered above it |
| `committing-changes` | governs commit message *content* (Conventional Commits, scope, WHY-focus, sensitive-file rules) and authorship identity for mid-cycle commits | `umbod`-generated boundary commits (`feat`, `pi-ack`, `chore`) are compatible with that discipline; the commit-message skill is authoritative for mid-cycle content and identity shape; `umbod.agent.*` provides the LLM author identity those commits carry |
| `writing-reports` | governs `__reports__/<topic>/` artifacts | unchanged; `umbod finish-cycle` records report paths in `ARTIFACTS.md` but never edits report content |

**Sensitive-file and secret-scan rules from `committing-changes` apply
unchanged.** `umbod finish-cycle` does not bypass them — if a pre-commit
hook from `committing-changes` rejects a stage, the cycle exits with a
remediation note and the LLM addresses the finding next cycle. There is
no `--force`, no `--no-verify` path through the cycle boundary.

## See also

- `folder-spec.md` — file roles, STATUS schema, the seven-state FSM
- `cycle-protocol.md` — the per-cycle 6-step script
- `umbod-cli.md` — `init`, `next`, `begin-cycle`, `finish-cycle`, `close`,
  `diff` command details
