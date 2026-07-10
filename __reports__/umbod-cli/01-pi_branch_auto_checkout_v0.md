# PI-branch guard refuses instead of auto-checking-out, and `finish-cycle` never re-aligns HEAD after merging — Observation (v0)

Date: 2026-07-10

---
type: observation
topic: umbod-cli
spotted-during: PI audit of daily `umbod questions`/git friction, requested by the user as a dedicated read-only investigation (not tied to an active code change)
date: 2026-07-10
domain: code
confidence: confirmed
urgency: low
deferred-because: Read-only investigation session; user asked for observation reports to cold-start a fresh engineering thread rather than an in-thread fix.
---

## What Was Noticed

The PI routinely hits a hard refusal when running PI-only commands (most often `umbod questions --answer`) because their local checkout is still on a topic branch from prior git work — correct, intentional protective behavior, but recurring daily friction. Investigation surfaces the actual mechanism and a relevant asymmetry:

- The guard (`assert_head_on_working_branch`) is a simple, side-effect-free string comparison of the current branch against `umbod.pi.branch` (default `"main"`) — it has no soft/non-erroring variant, so today it can only refuse, never recover.
- `umbod` already has a trusted, tested branch-switching primitive (`checkout_topic_branch`) sitting in the same module as the guard and the merge automation, but it only checks out **topic** branches, never the PI branch — so "the code already knows how to switch branches safely" is true, but not for the direction the PI needs.
- More importantly: the existing `finish-cycle` no-fast-forward merge-back (`topic → main`) **never re-aligns HEAD to the PI branch after merging** — it advances the PI branch's git ref but deliberately leaves HEAD on the topic branch, with a code comment stating the caller is responsible for re-aligning, a responsibility no caller currently discharges. This is very likely the direct cause of the friction the PI experiences: right after a `finish-cycle`, HEAD is still on the topic branch even though the PI branch has silently moved forward, so the next PI-side command trips the guard.

## Context

User provided three numbered observations from daily driving of the `umbod` CLI in this session; this report covers observation (2) in full. A parallel Explore agent traced the guard (`src/git_ops.rs`), all of its call sites across `src/commands/pi/*` and `src/commands/shared/questions.rs`, the existing `merge_no_ff` automation and its `finish-cycle`/`begin-cycle` call sites, and the existing `checkout_topic_branch` helper, cross-checked against `tests/cmd_pi_branch_alignment.rs`, `tests/git_ops_merge_no_ff.rs`, and `tests/cmd_finish_cycle.rs`.

## Location Map

- `skills/umbod/scripts/umbod/src/git_ops.rs:245-263` — `assert_head_on_working_branch`, the guard itself; simple `actual == expected` comparison, no dirty-tree check (it never mutates).
- `skills/umbod/scripts/umbod/src/git_ops.rs:265-290` — `working_branch_config()` (reads `umbod.pi.branch` from git config) and `working_branch()` (defaults to `"main"` if unset).
- `skills/umbod/scripts/umbod/src/git_ops.rs:214-233` — doc comment explaining the guard's rationale (PI-mutating commands edit protocol-canonical files that must land on the working/PI branch, not silently on whatever branch HEAD happens to be on).
- `skills/umbod/scripts/umbod/src/git_ops.rs:155-212` — `checkout_topic_branch(repo, slug)`: existing, tested, safe checkout primitive (no-op short-circuit, dirty-tree gate, branch-existence check, non-force `CheckoutBuilder`) — hardcoded to `format!("topic/{slug}")`, not generic over arbitrary branch names.
- `skills/umbod/scripts/umbod/src/git_ops.rs:791-943` — `merge_no_ff(repo, from_ref, into_branch, options, sig)`, the existing no-fast-forward merge automation.
- `skills/umbod/scripts/umbod/src/git_ops.rs:834-842` and `:926-940` — the "only update HEAD if we're currently on `into_branch`" fallthrough; comment at `:834-836` states "When HEAD is elsewhere the caller is responsible for re-aligning."
- `skills/umbod/scripts/umbod/src/commands/llm/finish_cycle.rs:394-410,637-660` — `merge_back_to_main_or_refuse`, the call site that merges `topic/<slug> → main` via `merge_no_ff` as the final automatic step of every `finish-cycle` run; never calls `assert_head_on_working_branch` or any checkout before or after merging.
- `skills/umbod/scripts/umbod/src/commands/llm/begin_cycle.rs:184-228` — the symmetric `<pi-branch> → topic/<slug>` merge with `ff_when_possible: true` (for context; not the friction source).
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:659-663` — the specific guard call site the user hits (`umbod questions --answer`), immediately before resolving the topic and calling `set_answer`.
- `skills/umbod/scripts/umbod/src/commands/doctor.rs:83-94` — `EnvReport.on_pi_branch`, a second, independent read-only diagnostic (`umbod doctor`) that already knows how to detect "not on PI branch" for reporting, but does not act on it — a candidate for cross-referencing rather than reusing directly.
- `skills/umbod/scripts/umbod/docs/cli.md:25-41` — documents the guard's existence, the full list of gated commands (`ack, inbox, pause, resume, reopen, close, priority, repair, questions (write mode)`), and the merge automation's trigger points; does not discuss or plan any auto-checkout behavior.
- `skills/umbod/scripts/umbod/tests/cmd_pi_branch_alignment.rs` — dedicated test file; `checkout_topic_branch` helper at lines 112-120 is a test-only raw `set_head`+forced-checkout, distinct from the production helper of the same name; `assert_refused_on_main` (126-140), `gate_honors_configured_branch` (246), `gate_defaults_to_main_when_unset` (330).
- `skills/umbod/scripts/umbod/tests/cmd_questions.rs:691-708` — `cmd_questions_answer_off_main_refused`, the specific regression test for the guard on the answer path.
- `skills/umbod/scripts/umbod/tests/git_ops_merge_no_ff.rs:145-207` — `merge_no_ff_makes_merge_commit` and siblings; every test in this file checks out `into_branch` before merging — i.e. no existing test covers the actual `finish-cycle` shape (merging into a branch that is *not* currently checked out).
- `skills/umbod/scripts/umbod/tests/cmd_finish_cycle.rs:797-826` — `finish_cycle_merges_open_outcome_to_main`; asserts the merge landed via a raw ref lookup (`repo.find_reference`) and never checks HEAD's shorthand — consistent with HEAD staying on the topic branch after `finish-cycle` completes.

## Evidence

- Guard error message, `git_ops.rs:258-262`: `` umbod subcommand must run on `main` (current: `topic/alpha`). Run `git checkout main` from the project root and retry. `` — a plain refusal with a manual-recovery instruction, no auto-recovery path.
- `merge_no_ff`'s HEAD-realignment comment, `git_ops.rs:834-836`: only updates HEAD "if we're currently on the into branch... When HEAD is elsewhere the caller is responsible for re-aligning" — and no caller (`finish_cycle.rs`) currently does that re-alignment for `topic → main`.
- `tests/cmd_ack.rs`-equivalent check: `tests/cmd_ask.rs` (the worker-side "raise a question" command) has zero branch/guard assertions — confirming only the PI-side answer path is gated, consistent with the guard's stated rationale (protects PI-canonical files, not worker-side ones).

## Hand-off Questions

<!-- Working theory: the cleanest fix is not a generic "auto-checkout on any guard failure" behavior bolted onto `assert_head_on_working_branch`, but closing the specific asymmetry in `finish-cycle`: have it re-align HEAD to the PI branch itself once its merge-back completes, since it is the operation that moved the PI branch ref forward in the first place. That would eliminate the single most common trigger of the friction without touching the guard's refuse-by-default posture for every other case (e.g. a PI who's mid-way through unrelated topic-branch work and legitimately shouldn't be silently switched out from under them). -->
- Should `finish-cycle` checkout the PI branch as its final step (reusing `checkout_topic_branch`'s internals, generalized to accept an arbitrary branch name), or is leaving HEAD on the topic branch after `finish-cycle` intentional (e.g. so a PI can keep reviewing topic-branch state before switching back)? This needs the PI's own workflow intent, not just the code.
- Separately/instead: should `assert_head_on_working_branch` gain an auto-checkout-and-retry mode for the specific case of PI-only commands (guarded by a clean tracked tree, mirroring `checkout_topic_branch`'s existing dirty-tree gate), rather than only ever refusing? If so, should this be opt-in (a flag or config setting) given the guard's rationale is explicitly about preventing *silent* landing on the wrong branch — auto-switching *the operator's own checkout* without confirmation is a different risk profile than the current read-only comparison.
- If auto-checkout is pursued, does it need a new non-erroring variant of the guard (returning `(bool, expected, actual)`) or is catching `UmbodError::Refused` and re-dispatching acceptable? The former is more explicit; the latter reuses the existing function unchanged but is coarser.
- Is the missing `git_ops_merge_no_ff.rs` test coverage for merging into a not-currently-checked-out branch (the actual `finish-cycle` shape) worth adding regardless of which fix direction is chosen, since it's the one behavior no current test exercises?

## Scope Boundary

This report authorizes investigation and design of PI-branch checkout ergonomics (guard behavior and/or `finish-cycle`'s HEAD re-alignment) only. It does not authorize changes to `umbod questions` read or write behavior (see the two companion reports in this batch) or to `begin-cycle`'s merge direction, which was traced only for context.
