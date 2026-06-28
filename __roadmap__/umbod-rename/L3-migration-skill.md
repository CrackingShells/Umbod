---
node: L3-migration-skill
status: planned
---

# Leaf L3 — Author the self-retiring `migrating-to-umbod` skill

A throwaway skill that migrates one already-`wkas`-initialized repo to the
`umbod` namespace. Explicitly ephemeral: its `SKILL.md` states it must be
deleted after the four known repos are migrated.

## Deliverables

- `skills/migrating-to-umbod/SKILL.md` with:
  - frontmatter `name: migrating-to-umbod`, description noting it is a one-shot
    migration to be retired after use.
  - a prominent "EPHEMERAL — delete after all managed repos migrated" banner.
  - an idempotent, re-runnable procedure operating on the repo at the current
    working directory:
    1. **git config:** for each of `pi.branch`, `agent.name`, `agent.email`,
       copy `wkas.<k>` → `umbod.<k>` if the source exists and the destination
       is unset, then unset `wkas.<k>`.
    2. **state dirs:** in every `__threads__/<topic>/`, `git mv` or move
       `.wkas/` → `.umbod/` (preserving `ack`, `counter`, `cycle.lock`).
    3. **snapshot refs:** for each `refs/wkas/snapshots/*`, create the matching
       `refs/umbod/snapshots/*` and delete the old ref.
    4. **sentinels:** rewrite `# wkas-managed` markers in `.gitignore` and
       `.git/hooks/pre-commit` → `# umbod-managed` (or re-run `umbod init` to
       regenerate them) and the `.wkas/` gitignore entry → `.umbod/`.
    5. **verify:** run `umbod doctor` and require green.
  - a precondition check that the `umbod` binary is on PATH (else instruct to
    build it from `skills/umbod/scripts/umbod`).
  - idempotency guarantee: re-running on an already-migrated repo is a no-op
    that still ends green.

## Success Gates

- The skill is self-contained and references only `umbod` commands (plus the
  `wkas`→`umbod` source names it is migrating from).
- A dry-run reading of the procedure covers all four breaking namespaces from
  L1 (config keys, `.wkas/` state, `refs/wkas/`, `# wkas-managed` sentinels).
- The "delete after use" instruction is present and unambiguous.
