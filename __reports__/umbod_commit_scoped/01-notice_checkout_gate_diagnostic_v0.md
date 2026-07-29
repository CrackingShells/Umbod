# checkout gate diagnostic — Notice (v0)

Date: 2026-07-30

---
type: notice
title: Distinguish index-only dirt from a modified working tree
tag: improvement
effort: S
reversibility: trivial — diagnostic wording only, no gate logic changes
evidence: verified
spotted-during: fixing the ack phantom-dirty-index bug, whose symptom surfaced through this gate
date: 2026-07-30
status: open
---

## TL;DR
- The dirty-tree refusal cannot distinguish a stale index from a real edit.
- Its advice was unfollowable for weeks: nothing to commit, nothing to stash.
- Better wording could mask a genuine bug as a routine hygiene prompt.

## Context
`git_ops::checkout_branch`'s gate is **correct and must not be weakened** — a clean working branch is a real precondition, and cleaning up after the PI is not a working agent's job. But its message, "working tree has uncommitted tracked changes; commit or stash, then re-run", was actively misleading during this bug: `git commit -a` left the state at `MM` and `git add -A && git commit` reported "nothing to commit", because there genuinely was nothing to commit. Only `git add` or `git reset` cleared it. The PI did that by hand for weeks.

## Scope Delta
- The refusal would inspect the offending entries and, when `HEAD == worktree` but the index differs for every one, say so — an index-only disagreement, not a modified working tree.
- The remedy line would then name the action that actually works (`git add <paths>` / `git reset`) rather than commit-or-stash.
- Gate *logic* is untouched: same `StatusOptions`, same refusal, same exit code. Diagnostic text only.
- The `include_untracked(false)` scoping and the `E_REFUSED` mapping stay exactly as they are.
- Would touch `git_ops.rs`'s refusal strings, whose exact wording is pinned by `cmd_begin_cycle` tests — those assertions would need updating in lockstep.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | The gate stops sending the PI down a path that cannot work. An index-only disagreement is a *distinct* condition with a *distinct* remedy, and naming it converts a dead end into a one-command fix. | Refusal wording stays stable, byte-pinned by tests, and identical across the two callers that map it to their own recovery hints. That wording is currently short and unambiguous about the required end state; a longer conditional message is easier to get subtly wrong. |
| **Cost** | A friendlier message for index-only dirt risks normalising it. After this campaign, index-only dirt should be *impossible* from umbod's own commands — so a polished diagnostic for it may teach the PI to shrug at what is actually evidence of a new bug. | Should the class recur from a path this campaign did not cover, the PI again gets advice that cannot be followed, with no hint that the index is the culprit. The three-hash diagnosis has to be rediscovered from scratch. |

## If Accepted — Next Step
Open a dedicated thread; decide first whether the message should *warn that index-only dirt indicates a bug* rather than merely offering the fix — that framing choice is the substance here, not the wording.

## If Declined — Next Step
Archive. The regression coverage added by this campaign is the real defence; the diagnostic is a fallback for a class that should no longer occur.
