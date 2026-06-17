# wkas_ux — begin-cycle auto-checkout — Observation (v0)

Date: 2026-06-17

---
type: observation
topic: wkas_ux
spotted-during: investigating an agent complaint that it had to manually checkout topic/restart before begin-cycle would accept
date: 2026-06-17
domain: code
confidence: confirmed
urgency: medium
deferred-because: analysis only session; implementation deferred to a dedicated cycle
---

## What Was Noticed

`wkas begin-cycle` refuses with a hard error when HEAD is not already on
`topic/<slug>`. The diagnostic tells the caller to run `git checkout topic/<slug>`
manually. All documentation assigns the checkout responsibility to "the runtime"
(Cowork / `claude --print` / cron worktree). In practice no such runtime exists:
agents run directly in the repo on `main`, manually checkout the branch to
unblock themselves, then call `begin-cycle`. This creates avoidable UX friction
and protocol contamination (agents doing git operations the skill says are
forbidden).

## Context

Surfaced during a post-cycle agent report review. The cycle agent noted:

> "Runtime branch gap: the cycle woke on main, not topic/restart; I checked out
> the branch manually before begin-cycle (which would otherwise have refused)."

Subsequent analysis confirmed:
- The "runtime-owned worktree" design is consistently documented in every
  reference file but has never been instantiated by any actual runtime.
- `wkas` already owns both sides of the cycle-boundary branch merge (`main →
  topic` in `begin-cycle`, `topic → main` in `finish-cycle`). Auto-checkout
  belongs to the same ownership chain.
- The PI dirty-worktree concern (auto-checkout disrupting uncommitted PI edits)
  is moot: the PI's workflow is gated by `wkas ack` before the LLM can run a
  cycle. The topic is still in `needs-pi-review` state while the PI has
  unreviewed work, so `begin-cycle` would never be invoked on a live PI
  worktree.
- The creator of the skill itself made the same mistaken assumption (expected
  auto-checkout), confirming the current model has a discoverability problem
  regardless of correctness.

## Location Map

```
Implementation
  skills/working-async/scripts/wkas/src/commands/llm/begin_cycle.rs
    Lines 151–157  assert_head_on_topic_branch call-site
    Lines 407–430  assert_head_on_topic_branch function — pure refuse, no checkout

  skills/working-async/scripts/wkas/src/git_ops.rs
    create_topic_branch — creates branch ref, explicitly does NOT checkout
    merge_no_ff — the only place repo.checkout_head() is called (post-ref-move only)

Documentation (all require update)
  skills/working-async/references/git-discipline.md
    Section §2  "Worktrees — runtime-owned, not wkas-owned"
    Lines 51–93  responsibility table assigns checkout to runtime

  skills/working-async/references/cycle-protocol.md
    Line 52   "The runtime is responsible for invoking the cycle agent inside
               a worktree of topic/<slug>"
    Lines 91–92  mentions "runtime-owned-worktree contract"

  skills/working-async/references/folder-spec.md
    Line 62   "worktrees are runtime-owned, not wkas-owned"
    Line 72   "The LLM cycle agent runs inside a worktree of topic/<slug> that
               the runtime spawned"

  skills/working-async/scripts/wkas/docs/cli.md
    Line 799   wake does not checkout topic/<slug> — runtime provisions worktree
    Lines 908–910  begin-cycle error recovery: "run git checkout topic/<slug>"

Tests
  skills/working-async/scripts/wkas/tests/cmd_begin_cycle.rs
    cmd_begin_cycle_refuses_when_head_not_on_topic_branch  (lines 312–330)
    All happy-path tests pre-call checkout_topic_branch() helper before begin-cycle
```

## Evidence

1. `assert_head_on_topic_branch` (begin_cycle.rs:407–430) — returns `Err(anyhow!(...))`, zero checkout logic.
2. `git_ops::create_topic_branch` docstring: "Does NOT check out the branch."
3. No command in the entire wkas source performs a branch switch. `checkout_head()` in `merge_no_ff` is a working-tree materialisation, not a branch switch.
4. Five reference files and cli.md all use identical language: "runtime-owned", "runtime provisions", "runtime spawned" — no variance.
5. Test `cmd_begin_cycle_refuses_when_head_not_on_topic_branch` documents the precondition explicitly: "run_begin_cycle refuses unless HEAD is on this branch".
6. Agent cycle report quoted above is primary field evidence of the friction.

## Hand-off Questions

Working theory: `assert_head_on_topic_branch` should be replaced with a checkout step — if HEAD is not on `topic/<slug>`, do `git checkout topic/<slug>` (requiring a clean working tree, returning a typed error if dirty), then continue. The "runtime-owned worktree" language should be excised from all docs and replaced with "wkas begin-cycle checks out topic/<slug> if not already there."

- Should the checkout require a clean index, or also a clean working tree (unstaged changes)? `git2`'s checkout fails on both by default; confirm this is the desired gate.
- Does `begin-cycle` need a new exit code for "dirty worktree, cannot auto-checkout" distinct from the current "wrong branch" error, or is one consolidated code sufficient?
- The test helper `checkout_topic_branch()` in `cmd_begin_cycle.rs` becomes the model for what `begin-cycle` itself will do — verify the helper's implementation matches the desired behavior before porting it to production.
- `git_ops.rs` has no public branch-switch function; a new `checkout_branch(repo, branch_name)` helper is likely needed. Should it live alongside `create_topic_branch` in `git_ops.rs`?
- All four doc files referencing the "runtime" model need synchronized updates. Should this be one PR with both the code change and the doc sweep, or two sequential PRs?
- Are there any PI commands (`pause`, `resume`, `reopen`) that call `assert_head_on_main` — the symmetric check — that should be re-examined for the same UX question?

## Scope Boundary

This report does not authorize changes to any source or documentation file; it captures context for a future implementation cycle only.
