# ref_folder_spec

**Goal**: Author `references/folder-spec.md` — the canonical specification of the folder protocol (`__threads__/<topic>/`), file ownership, STATUS.md schema, FSM, auto-flip rules, and `_errands` convention.
**Pre-conditions**:
- [ ] Branch `task/ref-folder-spec` from `milestone/working-async-skill`
- [ ] `skill_md` leaf has scaffolded `skills/working-async/references/`
**Success Gates**:
- ✅ `references/folder-spec.md` exists, ~250–400 lines
- ✅ Documents the four top-level files (STATUS, INTENT, INBOX, QUESTIONS), the `cycles/` subdir, and the role-asymmetry table
- ✅ Documents the STATUS.md frontmatter schema, the six-state FSM with diagram, and all auto-flip rules including resolution-shaped signal classification
- ✅ Documents the QUESTIONS.md format (`## Q-NNN`, `*answer:*` block) and the `_errands/` topic convention
- ✅ Cross-links to `cycle-protocol.md` and `git-discipline.md`
- ✅ Product-neutral; no Cowork/OpenClaw mentions
**References**: [R01 §Folder protocol / §STATUS.md / §FSM / §QUESTIONS.md format / §_errands](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author folder-spec.md

**Goal**: Write the spec.

**Implementation Logic**:
1. Sections to include (in order):
   - **Layout** — directory tree showing `__threads__/<topic>/` with the four files and `cycles/cycle-NNN/{HANDOFF,WORKLOG,ARTIFACTS}.md`. Note that `__roadmap__/`, `__reports__/`, and the project's actual work artifacts (drafts, code, data) live at project root, NOT inside threads.
   - **Role asymmetry** — table: PI writes (STATUS overrides, INTENT, INBOX, QUESTIONS answers) vs LLM writes (cycle dirs, INTENT-read-only, QUESTIONS asks via `wkas ask`, STATUS auto-updates).
   - **STATUS.md schema** — full frontmatter with field meanings; note that `last_cycle_at` and `last_pi_signal_at` are computed live from filesystem, not stored.
   - **State machine** — text + ASCII diagram of the six states and transitions. Reference the `cycle-protocol.md` for triggers.
   - **Auto-flip rules** — content-hash predicate (sync-safe), resolution-shaped signal classification (the four classes plus ambient/none), stall counter mechanics. Include the rule that `Stalled` does NOT auto-flip.
   - **QUESTIONS.md format** — the `## Q-NNN` schema with `*asked:*` and `*answer:*` lines; the open-iff-empty-answer rule; PI answers in place; `wkas ask` produces new entries.
   - **INBOX.md format** — freeform; PI-appended; LLM-consumed via `wkas inbox-ack`; entries tagged `re: cycle-NNN[/path]` count as resolution-shaped signals.
   - **Cycle dir immutability** — once `wkas finish-cycle` produces a cycle dir, files are read-only; PI comments on past cycles go via INBOX with `re:` prefix.
   - **`_errands/` convention** — a default topic for one-line tasks; same protocol, lower ceremony.
   - **What lives at project root** — the real work artifacts; explicit non-overlap with threads.
2. Liberal use of small Mermaid diagrams + short tables; no walls of prose.

**Deliverables**: `skills/working-async/references/folder-spec.md` (~250–400 lines).
**Consistency Checks**: `test $(grep -c '^## ' skills/working-async/references/folder-spec.md) -ge 9 && ! grep -qE 'Cowork\|OpenClaw' skills/working-async/references/folder-spec.md` (expected: PASS)
**Commit**: `feat(working-async): write folder-spec reference`
