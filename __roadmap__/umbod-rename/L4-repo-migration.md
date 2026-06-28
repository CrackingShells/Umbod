---
node: L4-repo-migration
status: planned
---

# Leaf L4 — Migrate the four managed repos (template, applied per repo)

Run `migrating-to-umbod` (L3) against each target repo, one implementer per repo
(parallel, isolated), each followed by a `spec-verifier` against these gates.

## Targets

- `/Users/hacker/Documents/src/CrackingShells/Hatchling`
- `/Users/hacker/Documents/career/Projects/CRPs_async`
- `/Users/hacker/Documents/src/LittleCoinCoin/usd-bio`
- `/Users/hacker/Documents/explore/llm_gen_robot_protocol`

Precondition: each target must actually be `wkas`-initialized (has `wkas.*`
config and/or `.wkas/` dirs); if a target is not initialized, record "nothing
to migrate" and pass it.

## Deliverables (per repo)

- `wkas.*` git config keys copied to `umbod.*` and the `wkas.*` keys removed.
- Every `__threads__/<topic>/.wkas/` moved to `.umbod/` with contents intact.
- Every `refs/wkas/snapshots/*` recreated as `refs/umbod/snapshots/*`; old refs
  removed.
- `.gitignore` + pre-commit `# wkas-managed` sentinels → `# umbod-managed`;
  gitignore entry `.wkas/` → `.umbod/`.

## Success Gates (per repo)

- `git config --local --get-regexp '^wkas\.'` returns nothing; the equivalent
  `umbod.*` keys are present with the same values.
- No `.wkas/` directory remains under `__threads__/`; `.umbod/` present with the
  same state files.
- `git for-each-ref refs/wkas/` returns nothing; `refs/umbod/snapshots/*`
  present with the same count as before migration.
- `rg -n 'wkas-managed' .gitignore .git/hooks/pre-commit` returns nothing.
- `umbod doctor` exits green.
- **Integrity:** in-flight topic `STATUS.md`, `INTENT.md`, and `cycles/`
  history are byte-identical to pre-migration (migration is namespace-only and
  must never touch cycle content) — verifier confirms via `git status` showing
  only the intended namespace changes.

## Observed pre-migration baseline (recon 2026-06-27)

Verifiers MUST confirm post-migration `umbod.*` / `.umbod/` / `refs/umbod/`
match these (count-preserving), and that no `wkas.*` / `.wkas/` / `refs/wkas/`
remain:

| Repo | `wkas.*` keys | `.wkas/` topics | `refs/wkas/` count |
|---|---|---|---|
| Hatchling | `pi.branch=dev` | errands | 6 |
| CRPs_async | `agent.name`, `agent.email` | crp | 34 |
| usd-bio | (none) | restart, v8-gap-closure | 10 |
| llm_gen_robot_protocol | (none) | platform-capability-survey, opentrons-translation-poc, protocol-source-landscape, protocol-ir-design | 20 |

Note: usd-bio and llm_gen_robot_protocol have NO local `wkas.*` config — their
migration is state-dir + refs + sentinels only. The migration must treat each
config key as conditional (copy only if present).

## After all four pass

- Retire the migration skill: delete `skills/migrating-to-umbod/`.
