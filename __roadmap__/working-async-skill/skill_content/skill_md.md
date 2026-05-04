# skill_md

**Goal**: Author `skills/working-async/SKILL.md` — primary directive (drive cycles via `wkas`), team-leader methodology subsection, build-bootstrap paragraph, navigation table to references. Product-neutral throughout.
**Pre-conditions**:
- [ ] Branch `task/write-skill-md` from `milestone/working-async-skill`
- [ ] Skill directory created (or create at this step)
**Success Gates**:
- ✅ `skills/working-async/SKILL.md` exists with valid frontmatter (`name: working-async`, third-person `description` ≤1024 chars)
- ✅ "Working as a team leader" subsection clearly states the two binding principles (delegate to sub-agents, verifier sub-agent before finish-cycle)
- ✅ Build-bootstrap section instructs the agent how to invoke `cargo build --release` if `wkas` is not on PATH
- ✅ Navigation table links to all six reference docs at correct paths
- ✅ No mention of Cowork, OpenClaw, or any specific runtime
- ✅ Frontmatter passes the playbook's skill-validation checks (sibling skills as reference)
**References**: [R01 §New skill: working-async / §Team-leader methodology](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md), [R02 reporting SKILL.md](../../../../skills/reporting/SKILL.md)

---

## Step 1: Scaffold skill dir + write SKILL.md

**Goal**: Create the skill directory tree and author the entry point.

**Implementation Logic**:
1. Create `skills/working-async/` and `skills/working-async/references/` (the seven reference files come from sibling leaves running in parallel — this leaf only depends on the directory existing).
2. Write `skills/working-async/SKILL.md` with sections:
   - **Frontmatter**: `name: working-async`; `description` (~3 sentences, third person, mentions FSM-driven async cycles, the `wkas` CLI as the structural enforcer, the team-leader methodology, and composition with `managing-roadmaps`/`writing-reports`/`committing-changes`). Substrate-neutral.
   - **The One Rule**: drive every structural mutation via `wkas`; never hand-edit STATUS.md, cycle dirs, or branch operations.
   - **Working as a team leader** (the methodology section). Two binding principles, ~5–8 lines each: (1) delegate substantive work to sub-agent threads; (2) dispatch a verifier sub-agent before `finish-cycle`. Plus a "why this matters" sentence and a pointer to `references/verifier-mandate.md`.
   - **Cycle protocol overview**: high-level walk-through (run `wkas wake` → read manifest → run `wkas diff` → run `wkas begin-cycle` → execute (with sub-agents + verifier) → run `wkas finish-cycle`). Pointer to `references/cycle-protocol.md` for the precise sequence.
   - **Build bootstrap**: a paragraph instructing the agent: "If `wkas --version` fails, build it: `cd skills/working-async/scripts/wkas && cargo build --release && export PATH=$PWD/target/release:$PATH`. The user must have a Rust toolchain available."
   - **Navigation table**: maps situation → reference file:
     | When... | Read |
     |---|---|
     | Setting up a topic / understanding files | `references/folder-spec.md` |
     | Running a cycle | `references/cycle-protocol.md` |
     | Branching, worktrees, tags | `references/git-discipline.md` |
     | Honesty, citations, escalation | `references/honesty-contract.md` |
     | Dispatching the verifier sub-agent | `references/verifier-mandate.md` |
     | CLI command reference | `references/wkas-cli.md` |
   - **Composition note**: pointer to `managing-roadmaps` (when work needs leaf-task decomposition) and to `writing-reports` (for the per-cycle stakeholder-reviewable report — the type chosen by the agent per cycle).

**Deliverables**: `skills/working-async/SKILL.md` (~80 lines), `skills/working-async/references/` (empty directory).
**Consistency Checks**: `ls skills/working-async/SKILL.md skills/working-async/references/ && ! grep -qE 'Cowork|OpenClaw' skills/working-async/SKILL.md` (expected: PASS)
**Commit**: `feat(working-async): scaffold skill dir and author SKILL.md`
