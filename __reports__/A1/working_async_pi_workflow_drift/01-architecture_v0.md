# Architecture: umbod-skill — PI files on main, runtime owns worktrees

## Executive summary

The amendment refactors the responsibility boundary between `umbod` and the LLM-runtime around `git worktree`. Pre-A1, `umbod init` created and `umbod close` removed worktrees at a fixed path (`<project>/.umbod/worktrees/<slug>/`), and the four PI-facing files lived only on `topic/<slug>` inside the worktree. Post-A1, the four PI files live on the `main` branch at the conventional project-root path (`<project>/__threads__/<topic>/`), the `topic/<slug>` branch isolates LLM cycle commits in git history, and the LLM-runtime (Cowork / `claude --print` / scheduled task) owns whatever worktree mechanism it uses to host the topic branch checkout. `umbod` no longer creates or removes worktrees.

## Current state (pre-A1)

```mermaid
flowchart LR
    subgraph proj[Project root]
        readme[README.md]
        roadmap["__roadmap__/"]
        reports["__reports__/"]
        umbod_dir[".umbod/worktrees/&lt;slug&gt;/"]
    end
    subgraph wt["worktree at .umbod/worktrees/&lt;slug&gt;/"]
        thr["__threads__/&lt;slug&gt;/&lpar;STATUS, INTENT, INBOX, QUESTIONS&rpar;"]
        cyc["__threads__/&lt;slug&gt;/cycles/cycle-NNN/"]
    end
    main[main branch]
    topic["topic/&lt;slug&gt; branch"]
    main --> proj
    topic --> wt
    umbod_dir -.checkout of topic.-> wt
```

Pre-A1 invariants:
- `__threads__/<slug>/` exists only on `topic/<slug>`, only visible inside the worktree
- PI must `cd .umbod/worktrees/<slug>/` to edit `INTENT.md`
- `umbod init` creates the worktree as a side effect; `umbod close` removes it

## Proposed state (post-A1)

```mermaid
flowchart LR
    subgraph proj[Project root on main]
        readme[README.md]
        roadmap["__roadmap__/"]
        reports["__reports__/"]
        thr["__threads__/&lt;slug&gt;/&lpar;STATUS, INTENT, INBOX, QUESTIONS&rpar;"]
    end
    subgraph topic_history["git history of topic/&lt;slug&gt;"]
        thr_topic["...same __threads__/&lt;slug&gt;/ files..."]
        cyc["__threads__/&lt;slug&gt;/cycles/cycle-NNN/"]
    end
    main[main branch] --> proj
    proj -. branched at init .-> topic_history
    topic_history -. merged --no-ff at close .-> main
    runtime["LLM runtime &lpar;Cowork / claude -p / cron&rpar;"] -. spawns agent in worktree of .-> topic_history
```

Post-A1 invariants:
- `__threads__/<slug>/` exists at project root on main, just like `__roadmap__/` and `__reports__/`
- PI edits `INTENT.md` at the conventional path on main; no worktree indirection
- `umbod init`'s initial commit lands on main; `topic/<slug>` is branched from main HEAD at that commit
- LLM cycles add `cycles/cycle-NNN/...` commits on `topic/<slug>` only (git history isolation)
- The runtime decides where to spawn the cycle agent (any worktree of `topic/<slug>`); `umbod` does not own that location
- `umbod close` merges `topic/<slug>` → `main` with `--no-ff`; the runtime cleans up its own worktree

## Decoupling the two data lifetimes

The fundamental design insight surfaced by this amendment: the topic carries two qualitatively different kinds of data.

| Data kind | Lifetime | Owner | Location |
|---|---|---|---|
| **PI mailbox** (STATUS, INTENT, INBOX, QUESTIONS) | Spans the topic's life; PI edits continuously | PI | `<project>/__threads__/<slug>/*.md` on main |
| **Cycle artifacts** (HANDOFF, WORKLOG, ARTIFACTS per cycle dir) | Per-cycle, append-only | LLM | `<project>/__threads__/<slug>/cycles/cycle-NNN/*.md` on `topic/<slug>`, merged into main at close |

The worktree-per-active-topic mechanism (review finding C2 in the original plan) was originally introduced to isolate **cycle commits** from main — and that purpose remains valid. The error pre-A1 was conflating cycle-commit isolation with PI-mailbox isolation: the PI's mailbox does not need worktree isolation; only the LLM's cycle commits do. Decoupling restores PI accessibility without giving up cycle-history isolation.

## `umbod ack` enhancement (sub-decision)

The `umbod ack <topic>` command pre-A1 wrote a marker file (`<topic_root>/.umbod/ack`) detected by the auto-flip predicate. Post-A1 it ALSO commits any pending edits to the four PI files on main using a new `CommitType::PiAck` so the message reads `pi-ack(<slug>): <summary>`. Rationale:

1. The PI's natural workflow is "edit files; tell umbod I'm done." `umbod ack` already encoded "I'm done"; extending it to also commit lets the PI run one command instead of two (`git commit` + `umbod ack`).
2. Multiple back-to-back `umbod ack` runs are idempotent — if no PI files differ from HEAD, no commit is made; only the marker is refreshed.
3. The standardized commit prefix (`pi-ack(<slug>):`) lets a downstream LLM grep `git log --grep '^pi-ack'` to surface every PI commit trivially. Without this, distinguishing PI commits from LLM cycle commits in `git log` requires heuristics.
4. The pre-commit hook's `umbod validate` runs against working-tree state (filesystem). Since `umbod ack` commits via libgit2 (which bypasses hooks, consistent with `init` / `pause` / `close` / `priority`), the hook won't fire at ack time; subsequent manual `git commit` against valid PI files passes validation cleanly.
5. The auto-flip predicate (`state::classify_signal`) is filesystem-based, not git-ref-based. Committing PI changes does NOT alter the signal classification — the filesystem state is identical before and after the commit. The marker remains the explicit-intent record; the commit becomes the durability mechanism.

Scope: only the four PI files (`STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md`). Other staged or unstaged changes in the worktree are left alone — `umbod ack` is scoped to the topic's PI mailbox, not arbitrary project edits.

## Migration strategy

The migration is internal-only — no users yet, no production deployments. Sandboxes (`tests/test_<N>/`) are throwaway by design. Migration plan:

1. Land amendment leaves on `task/amendment-a1` and merge into `milestone/umbod-skill`.
2. Discard the existing `tests/test_1/` sandbox; stand up `tests/test_2/` per the corrected pre-flight (no worktree symlink dance; just commit on main).
3. Re-run the 12-step verification walkthrough on `tests/test_2/`.
4. Author `__reports__/umbod_skill_e2e/00-walkthrough_v0.md` and `01-knowledge_transfer_v0.md` per the existing walkthrough leaf's success gates (now relocated under the amendment subtree).

## Tradeoffs and tensions

- **Tradeoff: who owns worktree lifetime?** Pre-A1 `umbod` owned it (consistent UX, but couples PI commands to git mechanics). Post-A1 the runtime owns it (decoupled, but the runtime contract is implicit — different runtimes may handle worktrees differently). Mitigation: the SKILL.md and `cycle-protocol.md` post-A1 explicitly document "the runtime is responsible for invoking the cycle agent inside a worktree of `topic/<slug>`", making the contract surfaceable.
- **Tradeoff: worktree convenience helper.** Some PIs may want a `umbod worktree create <slug> <path>` convenience for ad-hoc local cycle execution. Out of scope for A1; deferred to a future amendment if real usage demands it.
- **Tension: backward compatibility.** None to maintain — no prior deployments. A1 is a clean rewrite.

## Risks

- **Pre-commit hook validation flow under `umbod ack`'s commit.** The hook bypass via libgit2 is consistent with existing PI-mutating commands; verified by the validation test set in `precommit_e2e.rs`. New ack-commit tests in A1 exercise the same path.
- **Auto-flip detection of PI edits committed via ack.** The classifier reads filesystem; commits don't change filesystem state at the moment of classification. Verified by the `auto_flip` test fixture set, which already detects content-hash drift independent of git ref state.
- **Worktree of topic/<slug> at runtime invocation may not exist.** Out of `umbod`'s scope post-A1; the runtime must guarantee it. Documented in `cycle-protocol.md` as a runtime contract.

## Open questions for review

None — the architectural shift is internal, validated against the plan's reinterpretation, and consistent with all surviving design constraints (FSM, auto-flip semantics, snapshot refs, cycle tags, pre-commit hook, dirtree-rdm cross-skill integration, committing-changes scope discipline).
