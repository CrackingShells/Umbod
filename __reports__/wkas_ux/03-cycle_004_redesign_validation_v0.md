# wkas_ux — Notice: Cycle-004 validates the cycle-003 redesigns (v0)

Date: 2026-05-18

---
type: notice
title: Cycle-004 validates the cycle-003 redesigns with two residual gaps
tag: validation
effort: M
reversibility: review-only
evidence: cycle-004.stream.jsonl + analysis.md + cycle-003 baseline
spotted-during: PI's PI-thing on main + cycle-4 firing on test_3/crp after cycle-003-redesigns campaign
date: 2026-05-18
status: open
---

## TL;DR

Cycle 4 fired on `tests/test_3/crp` with the redesigned `wkas` and closed `result/success` in 79 turns. The architectural change — `finish-cycle` now merges the closed cycle back to `main` with `--no-ff` — visibly took: sandbox `main` now carries `Merge topic/crp into main (close cycle-004)` immediately. The verifier sub-agent was substantively engaged for the first time across four cycles (16 tool calls including 8 Bash, plus a second verifier pass). Three real residual gaps remain: (a) the agent still defaults to `git commit --no-verify` for mid-cycle commits despite the hook no longer requiring it, (b) the verifier's structured-evidence verdict block from the rewritten mandate is not pasted verbatim into HANDOFF.md — only a one-line summary lands in WORKLOG, and (c) the agent never loaded the `writing-reports` skill and authored three reports whose names mimic the existing taxonomy but do not match any authorized report type.

## Friction status — cycle-003 → cycle-004

| # | Cycle-003 friction | Cycle-004 status | Evidence |
|---|---|---|---|
| 1 | L3 gate × pre-commit hook deadlock forcing `--no-verify` escape | **partially fixed** | Hook redesign in place (the orphan-cycle predicate no longer fires on `topic/*`). But the agent invoked `git commit --no-verify` 8 times for mid-cycle commits without first attempting a normal `git commit`. The hook accepts them now — the agent's habit / cargo-cult from cycle-3 persists. |
| 2 | `wkas validate --json` exit-1 on orphan-cycle | **fixed** | The orphan-cycle predicate was removed from the hook-side `validate_topic` (relocated to `wake` as advisory + `begin-cycle` refuse-on-orphan-without-resume). Cycle-4 never called `wkas validate --json`; the path that misfired in cycle-3 no longer exists. |
| 3 | Verifier under-scoping — 4 reads, 0 bash, never inspected diff | **significantly improved** | First verifier sub-agent: **16 tool calls (8 Bash, 8 Read)** vs cycle-3's 4 Read / 0 Bash. A second verifier pass also ran (9 tool calls, 1 Bash + 8 Read). The agent read `verifier-mandate.md` 3 times across the cycle (vs 1× in cycle 3). |
| 4 | `colgrep` permission denials inside cycle 3 | **fixed** | The cycle-3 firing template's `--allowedTools` includes `Bash(colgrep *)`; same template used here. No `colgrep` permission denials in cycle-4 stream. |

## Stream-level evidence

**Merge-back to main worked.** Sandbox `git log main --oneline | head -4`:

```
fdb6754 Merge topic/crp into main (close cycle-004)
680e2ca chore(crp): close cycle-004
91698de chore(reports): add working_async_skill_e2e cycle-003 stream analysis
db876c6 docs(crp): add cycle-004 WORKLOG
```

The close commit, the cycle tag (`cycle/crp/004`), and the merge commit on main all landed in one `finish-cycle` invocation. PI now reads the closed cycle on `main` directly — no manual merge needed.

**`--abort-prior` worked.** The May-14 aborted firing left an empty `cycle-004/` dir and a snapshot ref. The cycle-4 agent ran `wkas begin-cycle crp --abort-prior` (call #13) which cleanly cleared the orphan and started a fresh `cycle-004`. The new orphan-detection-refuse-unless-flag path (relocated out of the hook) behaved correctly.

**Verifier engagement leapt.** Cycle-3 verifier did 4 Reads only — only thread files + the one findings report named in the dispatch prompt. Cycle-4 verifier:
- Spawned twice (first verifier mid-cycle, second verifier just before finish-cycle).
- First spawn: 16 child tool calls — 8 Bash (including `git diff --stat` enumeration of the cycle's touched files), 8 Read.
- Second spawn: 9 child tool calls — 1 Bash, 8 Read.
- Second verifier's verdict on the cycle: `minor-concern` with two named gaps (item-1 deferral, item-2 override not flagged) — substantive review.

The senior-reviewer mindset frame and the new `§3 What to inspect` plus `§5 Dispatch directive` are taking effect. Engagement is now reviewer-shaped, not checklist-shaped.

## New frictions surfaced

1. **`--no-verify` habit persists despite the hook no longer requiring it.** 8 of the agent's mid-cycle commits use `git commit --no-verify`. The agent never attempts a plain `git commit` first. Source of habit: either the cycle-protocol skill docs still reference the old need, or the agent learned the pattern from observing prior cycles. Worth tracing what in the skill instructs this — and replacing with "commit normally; the hook now accepts your topic-branch commits".

2. **Verifier verdict block doesn't reach HANDOFF.md.** The new mandate §4 prescribes a verbatim verdict block (with `inbox-coverage` / `intent-tracking` / `work-depth` / `recommended-action` lanes) pasted into HANDOFF.md. Cycle-4's HANDOFF.md ends right after the `next_decision` line. The verifier's findings appear only as a single sentence in WORKLOG.md: *"Verifier verdict (second pass): minor-concern. Two gaps named: item-1 deferral and item-2 override not explicitly flagged."* The lanes are not present.

3. **`writing-reports` skill not loaded — three reports written off-taxonomy.** Cycle-4's skill-load audit shows `working-async` + `committing-changes` only; no `writing-reports`. Cycle-3 had read `writing-reports/references/findings.md` before authoring its finding (a positive baseline). The three reports cycle-4 produced have names that mimic the existing kebab-title + `v0.md` shape but do not match any of the seven authorized types (observation / findings / notice / open-question / architecture / test-definition / knowledge-transfer):
   - `__reports__/crp/04-cdp2026_pipeline_completion_v0.md` — "completion" not in the type set
   - `__reports__/crp/05-structural_similarity_tool_rationale_v0.md` — "rationale" not in the type set
   - `__reports__/crp/06-structural_similarity_measurement_strategy_v0.md` — "strategy" not in the type set
   The agent picked plausible-looking names but skipped the skill that defines what each shape owes (frontmatter, sections, model-first / no-code-dump contract). Worth a `working-async` / `cycle-protocol` update making the `writing-reports` load explicit at the report-authoring step.

4. **Initial command friction on `wkas wake` and `wkas diff`.** The agent tried `wkas wake crp` (with topic arg) and `wkas diff` (no topic arg) — both rejected because the CLI signatures don't match. The agent recovered on the second attempt (`wkas wake` / `wkas diff crp`). Cosmetic but worth noting — the `wkas --help` output may not be clear on which take a topic and which don't.

5. **3× consecutive `wkas show crp --json` calls** mid-cycle (06:15:48 → 06:16:01). Likely the agent was iterating on a query. Worth a quick look at the surrounding context.

## Open follow-ups (out of scope for cycle-003-redesigns)

- **Audit the cycle-protocol / git-discipline skill docs for residual `--no-verify` instructions** that no longer apply after the hook redesign. Goal: get cycle-5's agent to stop reaching for `--no-verify` by default.
- **Make the verifier verdict block delivery to HANDOFF.md a finish-cycle precondition or post-step.** Either the agent dispatches the verifier and pastes the result, or finish-cycle itself enforces a non-empty verifier-verdict section in HANDOFF before stamping the tag. Lean toward the second — closer to the L3 gate's pattern.
- **Make the `writing-reports` skill load explicit in the cycle protocol.** Concretely, `cycle-protocol.md` should name `writing-reports` as a required-on-load skill at the step where the worker authors any report under `__reports__/<topic>/`, the same way `committing-changes` is named at the commit step. Today the protocol leaves the report-shape decision to the agent, which leaks off-taxonomy reports as cycle-4 demonstrated.
- **`wkas finish-cycle` first call errored, second succeeded.** Worth investigating whether the new merge-back step caused this or it was something earlier.

## Verifier engagement comparison (4 cycles)

| cycle | spawned? | child calls | bash | reads | reads-per-cycle-touched-files |
|---|---|---|---|---|---|
| 000 | yes | 5 | 0 | 5 | low (no diff enumeration) |
| 001 | yes | 4 | 0 | 4 | low |
| 002 | yes | 3 | 0 | 3 | low |
| 003 | yes | 4 | 0 | 4 | low |
| 004 (1st) | yes | 16 | 8 | 8 | **diff enumeration ran** |
| 004 (2nd) | yes | 9 | 1 | 8 | review pass |

The cycle-3 friction (verifier under-scoping) is the clearest improvement.
