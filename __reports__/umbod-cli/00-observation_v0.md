# wake auto-flip persists STATUS uncommitted — Observation (v0)

Date: 2026-07-07

---
type: observation
topic: umbod-cli
spotted-during: umbod v0.5.2 fix of Bug #1 (durable begin-cycle pi-reviewed flip)
date: 2026-07-07
domain: code
confidence: confirmed
urgency: medium
deferred-because: Same defect class as Bug #1 but a broader blast radius (many topics, PI branch); warrants its own cycle + tests rather than being folded into the begin/finish-cycle fix.
---

## What Was Noticed

`umbod wake` applies the `auto_flip` FSM rules to each topic and, when a rule fires, persists the new state to `STATUS.md` via `write_status` — but **never commits that write**. It is the identical invariant violation fixed for begin-cycle in v0.5.2 (Bug #1): a persisted FSM state change left in the working tree, not committed. A subsequent `git checkout -- STATUS.md`, `git stash`, `git reset --hard`, or any clean-tree hygiene by a sub-agent silently reverts the flip. `wake`'s own module doc (lines 7-8) states it "persists any state mutation to STATUS.md atomically" — atomic to disk, but not durable in git.

## Context

Spotted while fixing Bug #1, whose code comment explicitly said the begin-cycle uncommitted flip "mirrors how `wake`'s auto-flip writes STATUS uncommitted." The v0.5.2 campaign (`__roadmap__/umbod-handoff-hardening/`) was deliberately scoped to begin-cycle + finish-cycle. `wake` differs in blast radius: it can flip **multiple topics in one invocation**, and those STATUS files live on the **PI branch** (not a topic branch), so making the writes durable is a broader behavioral change (multi-topic commit? one commit per topic? attribution?) that deserves its own design pass.

## Location Map

skills/umbod/scripts/umbod/src/commands/llm/wake.rs:393 — `auto_flip(&topic.root, &mut status, &loader)` mutates `status.state`
skills/umbod/scripts/umbod/src/commands/llm/wake.rs:407 — `write_status(&topic.status_path, &status, &body)` — the uncommitted persist
skills/umbod/scripts/umbod/src/commands/llm/wake.rs:1-13 — module doc describing the "persist atomically" step
skills/umbod/scripts/umbod/src/commands/llm/begin_cycle.rs — `commit_status_flip` helper (v0.5.2, Bug #1 fix) — the canonical durable-STATUS primitive to reuse
skills/umbod/scripts/umbod/src/state.rs — `auto_flip`, `write_status`, `TopicState`, `Trigger`

## Evidence

- `wake.rs:407` calls `write_status` with no subsequent `repo.commit` / staging (contrast begin-cycle's v0.5.2 `commit_status_flip` call after its `write_status`).
- Bug #1's confirmed prod failure (usd-bio cycle-004) was exactly this mechanism for begin-cycle: a sub-agent's `git checkout -- STATUS.md` reverted an uncommitted flip, and the next command read the stale state.
- The begin-cycle fix's regression test (`begin_cycle_commits_pi_reviewed_flip`) demonstrates the failure/fix shape and can be adapted for wake.

## Re-observation Steps

1. In a scratch umbod project, drive a topic into a state where an `auto_flip` rule fires on `wake` (e.g. a `needs-pi-review` topic given a resolution-shaped PI signal, or a `blocked` topic whose hard questions are answered).
2. Run `umbod wake` (not `--dry-run`); confirm `STATUS.md` on disk shows the flipped state and `git status` shows it modified-uncommitted.
3. Run `git checkout -- __threads__/<slug>/STATUS.md`; confirm the state reverts to the pre-flip value — the flip is lost.

## Hand-off Questions

<!-- Working theory: wake should commit each auto-flip durably, reusing begin-cycle's `commit_status_flip`. The open design question is the multi-topic / PI-branch commit shape, not whether to fix it. -->
- Commit granularity: one commit per flipped topic, or one batched commit for all flips in a `wake` run? What commit message/scope (`chore(<slug>): auto-flip <from>→<to>`?)?
- Attribution: wake runs on the PI branch under a scheduled/automation identity — which signature (`agent_signature`? a wake-specific identity)?
- `--dry-run` must remain side-effect-free (no commits).
- Interaction with the L3 gate and downstream begin-cycle/finish-cycle: does committing wake flips change any existing assumptions about a clean PI branch?
- Can `commit_status_flip` be reused as-is, or does the PI-branch/multi-topic context need a variant?

## Scope Boundary

This report authorizes investigation and a future fix for `wake` only; it does **not** authorize changes to the v0.5.2 begin-cycle / finish-cycle code or its roadmap campaign.
