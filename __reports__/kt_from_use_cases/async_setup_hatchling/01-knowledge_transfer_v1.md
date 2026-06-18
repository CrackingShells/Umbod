# Async Setup: Hatchling — Knowledge Transfer (v1)

Date: 2026-06-18

## Executive Summary

- **What shipped:** Hatchling bootstrapped for `/working-async` FSM-governed cycles. `wkas.pi.branch dev` configured, `errands` topic initialized with authored INTENT.md, two pre-rebuild inbox entries appended, `hatchling-dev-daily` routine registered (weekdays 09:00 JST).
- **Primary outcomes:** Project is ready for async cycle sessions. The setup sequence exposed two bugs/doc gaps in `wkas 0.1.0` worth encoding in a future dedicated setup skill.

---

## Wins

- **`mcp__scheduled-tasks__create_scheduled_task` is the correct path** for routine registration — not `/schedule`, not manual SKILL.md authoring. The tool shows an approval dialog and writes the SKILL.md atomically.
- **`list_scheduled_tasks` before picking a cron** revealed three existing routines (1:15, 2:03, 10:04 JST). Conflict-checking before scheduling is fast and important.
- **PI vs. LLM command distinction is clean.** `wkas init`, `wkas inbox`, `wkas ack` use `user.*` for authorship; `wkas.agent.*` is set per-session before cycle work. Knowing this prevents confusion at setup time.
- **`wkas ack` doubles as the PI-file commit step.** On an `active` topic (no FSM transition needed), `wkas ack` still fires its commit pass: any of `STATUS.md`, `INTENT.md`, `INBOX.md`, `QUESTIONS.md` that differ from HEAD are committed atomically under a `pi-ack(<slug>): …` message. This replaces raw `git add/commit` for all PI file edits at setup time.
- **`wkas.pi.branch` is the single unlock** for non-`main` repos. One `git config --local` before the first `wkas init` is all it takes.

---

## Pain Points

1. **Stale binary silently broke `wkas inbox`.** The `wkas-pi-branch-config` feature was merged to source the morning of setup, but the installed binary at `/Users/hacker/.cargo/bin/wkas` was never rebuilt. The error message — `must run on 'main' (current: 'dev')` — looked like a config bug, not a staleness bug, because `wkas.pi.branch=dev` was correctly set and `wkas init` had already succeeded.

2. **`_errands` slug rejected by validator.** SKILL.md and `folder-spec.md` §9 both document `__threads__/_errands/` as the conventional first topic. The CLI slug validator (`^[a-z][a-z0-9_-]*$`) rejects the underscore-prefixed form. The correct slug is `errands`.

3. **No linear setup checklist exists.** The bootstrapping sequence had to be assembled from three documents: SKILL.md (build bootstrap, identity bootstrap, PI branch note), `folder-spec.md` §1/§9 (`__threads__` layout, `_errands` convention), and `wkas-patterns.md` §0 (agent identity). None of these is written for a PI doing first-time project setup.

4. **Routine prompt authoring has no template.** The other project routines (`crp-project-daily`, `usd-bio-daily-async-cycles`, `bio-protocols-to-robots-daily`) follow a consistent structure, but there is no formal template to copy. The Hatchling routine was authored by adapting those existing files.

---

## Root Causes

| Pain Point | Root Cause |
|---|---|
| Stale binary | `wkas` is installed via `cargo install` from a local source tree. No version check or freshness signal exists at CLI invocation time. `wkas init` succeeded because `init` predates the PI HEAD gate — it does not call `assert_head_on_pi_branch`; only the signaling commands (`inbox`, `ack`, `pause`, …) do. |
| `_errands` doc/code mismatch | The `_errands` convention likely predates the strict slug validator, or the validator was tightened after the docs were written. Either way, the reference docs were not updated when the constraint was added. |
| No setup checklist | `working-async` SKILL.md is written for an LLM agent running cycles, not for the PI bootstrapping a new project. The one-time setup path is implicit across three reference files. |
| No routine template | Routine authoring is undocumented; engineers copy existing routines by convention. |

---

## Next-Cycle Changes

These are the concrete steps that a dedicated **`wkas-project-setup`** skill should encode:

### Checklist (linear, in order)

```
1. VERIFY BINARY FRESHNESS
   - wkas --version  →  compare against source Cargo.toml version field
   - If stale: cd <working-async>/scripts/wkas && cargo install --path .

2. SET PI BRANCH (if not main)
   - git config --local wkas.pi.branch <branch>

3. ELICIT PI INTENT (interactive — before touching the filesystem)
   - Ask PI: what topic(s) to initialize? (default: errands)
   - For each topic: what is the intent? (INTENT.md content)
   - For each topic: is there a first inbox entry to prime the first cycle?

4. BOOTSTRAP TOPICS (one pass per topic from step 3)
   - wkas init <slug>            # slug = errands, NOT _errands (see Pain Points)
   - Author __threads__/<slug>/INTENT.md
   - (if inbox content provided) wkas inbox <slug> --append "<text>"
   - wkas ack <slug>             # commits all changed PI files atomically
                                 # (INTENT.md + INBOX.md in one pi-ack commit)
                                 # state stays active — no FSM side-effect at init time

5. REGISTER ROUTINE
   - Call mcp__scheduled-tasks__list_scheduled_tasks  →  check for schedule gaps
   - Call mcp__scheduled-tasks__create_scheduled_task with:
       taskId, description, prompt (self-contained), cronExpression (local TZ)

6. VERIFY
   - wkas status     →  all topics active
   - wkas next --explain  →  first eligible topic returned
```

### Instruction changes for the skill
- Hard-code the freshness check as step 1; it is silent-failure territory.
- Document `errands` (no underscore) with a callout: *"SKILL.md says `_errands` — use `errands`; the underscore prefix fails slug validation."*
- **Skill is interview-first, not checklist-first.** Elicit topic names, INTENT content, and initial INBOX entries from the PI before touching the filesystem. The LLM acts as an enhanced keyboard; it must not assume defaults without asking.
- Use `wkas ack <slug>` (not raw `git add/commit`) after authoring INTENT.md and appending INBOX entries. On an `active` topic it is purely the commit step; no FSM change occurs.
- Include the routine prompt template (coordinator + hard-rules block) as a fill-in-the-blanks scaffold, with project-path, PI-branch, and tooling as the three required fields.
- Note: `wkas.agent.*` is **not** set during project setup — it is set per-session at the start of cycle work.

---

## Artifacts to Preserve

| Artifact | Path |
|---|---|
| Setup plan (full step-by-step with rationale) | [`/Users/hacker/.claude/plans/we-will-be-tackling-optimized-anchor.md`](/Users/hacker/.claude/plans/we-will-be-tackling-optimized-anchor.md) |
| Hatchling routine prompt | [`/Users/hacker/.claude/scheduled-tasks/hatchling-dev-daily/SKILL.md`](/Users/hacker/.claude/scheduled-tasks/hatchling-dev-daily/SKILL.md) |
| Three existing routines (reference for prompt style) | `~/.claude/scheduled-tasks/crp-project-daily/`, `usd-bio-daily-async-cycles/`, `bio-protocols-to-robots-daily/` |
| `errands` INTENT.md | [`__threads__/errands/INTENT.md`](../../__threads__/errands/INTENT.md) |
| `errands` INBOX.md (two pre-rebuild entries) | [`__threads__/errands/INBOX.md`](../../__threads__/errands/INBOX.md) |

---

## Open Questions

- **Doc/code fix in `working-async`:** Should `folder-spec.md` §9 and SKILL.md be updated to use `errands` instead of `_errands`? Or should the slug validator be relaxed to allow underscore-prefixed slugs as a special case for the default topic? (The latter would require a `wkas` source change; the former is a docs-only fix.)
- **Skill scope:** Should the `wkas-project-setup` skill live inside the `working-async` skill repo as a companion bootstrapper, or as a standalone skill that imports `working-async` as a dependency?
- **Interactive vs. template-driven:** Should the setup skill prompt the PI interactively (ask for topic names, branch, schedule slot) or produce a template the PI edits after? Given the reminder-driven workflow, interactive is probably right — but it needs to handle the case where no macOS reminder exists yet.
- **Binary freshness signal:** Should `wkas` print a warning at invocation time when the installed version differs from the source Cargo.toml in the configured skill path? This would have surfaced the `inbox` failure immediately.
