---
node: L2-skill-rename
status: planned
---

# Leaf L2 — Rename skill dirs, docs, and perform directory moves

Token swaps: `working-async-setup`→`umbod-setup`, `working-async`→`umbod`,
`wkas`→`umbod`. Owns all `git mv` directory moves (coordinate with L1, which
edits crate file contents in place first).

## Deliverables

- Directory moves (via `git mv` to preserve history):
  - `skills/working-async/` → `skills/umbod/`
  - `skills/working-async-setup/` → `skills/umbod-setup/`
  - `skills/umbod/scripts/wkas/` → `skills/umbod/scripts/umbod/`
  - `skills/umbod/references/wkas-patterns.md` → `…/references/umbod-patterns.md`
- `SKILL.md` (both skills): `name:` frontmatter → `umbod` / `umbod-setup`;
  body prose rewritten (no `wkas` / `working-async` substring).
- `SKILL.md` "Build bootstrap": PATH export path updated to
  `skills/umbod/scripts/umbod/target/release`.
- All `references/*.md` and `scripts/umbod/docs/cli.md`: cross-references and
  prose updated to `umbod`; internal links to the renamed
  `references/umbod-patterns.md` fixed.
- `dist/working-async.skill` → `dist/umbod.skill` (rebuilt artifact reflecting
  the renamed skill).

## Success Gates

- `rg -i 'wkas|working[-_]async' skills/ dist/` returns nothing except
  intentional references inside `skills/migrating-to-umbod/` (the L3 migration
  skill, which must mention `wkas` to migrate away from it).
- Both `SKILL.md` files parse with valid frontmatter and `name:` = `umbod` /
  `umbod-setup`.
- No broken intra-repo markdown links (every relative link in the renamed
  references resolves to an existing file).
- `skills/umbod/scripts/umbod/` contains the crate; the old paths no longer
  exist.
