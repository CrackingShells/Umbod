# INTENT Template Asset

**Goal**: Author `assets/INTENT.template.md` — the PI-brief skeleton (Purpose / Deliverables / Scope / Done / Embedded-context) the PI fills in step A4.
**Pre-conditions**:
- [ ] `test-definition.md` (B-0) is done
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `skills/working-async-setup/assets/INTENT.template.md` exists with the frontmatter (`topic`, `created`) and the five Brief sections: Purpose, Deliverable(s), Scope boundaries, Done definition, Embedded context [static]
- ⬜ The Embedded-context section instructs pasting external data verbatim (self-containment); the template is a skeleton with placeholders, NOT pre-filled content — the PI authors it (A4 is `[PI-OWNED]`; this gate is structural only) [static]
**References**: [KT usd-bio v1 §Artifact C (INTENT skeleton)](/Users/hacker/Documents/explore/async_work_style/__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — the exact skeleton · [Approved plan §A4 + §Track B structure](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — INTENT.template.md is `[PI-OWNED]`; the PI authors, the LLM transcribes a dictated draft · [folder-spec §2](/Users/hacker/Documents/explore/async_work_style/skills/working-async/references/folder-spec.md) — INTENT is PI-write-only

## Step 1: Author the INTENT template skeleton

**Goal**: Write the PI-brief skeleton with placeholder sections and the verbatim-embed instruction.

**Implementation Logic**:
Create `assets/INTENT.template.md` transcribing KT artifact C: frontmatter (`topic: <slug>`, `created: YYYY-MM-DD`) and a `# Brief` body with five sections — Purpose (why the topic exists), Deliverable(s) (concrete outputs + where they live), Scope boundaries (explicit in/out), Done definition (the checklist that ends the topic), and an Embedded-context section instructing the PI to paste external backlog/data verbatim so autonomous cycles are self-contained. It must be a skeleton of placeholders, never pre-filled content: A4 is `[PI-OWNED]`, so this asset only provides structure — the PI (or a PI-dictated, PI-confirmed draft) supplies the content. This is the structural-only artifact behind the PI-ownership guardrail for INTENT.

**Deliverables**: `skills/working-async-setup/assets/INTENT.template.md` (frontmatter `topic`/`created`; `# Brief` with Purpose / Deliverable(s) / Scope boundaries / Done definition / Embedded-context placeholder sections)
**Consistency Checks**: `grep -qE '^## (Purpose|Deliverable|Scope|Done)' skills/working-async-setup/assets/INTENT.template.md && grep -qiE 'verbatim|paste' skills/working-async-setup/assets/INTENT.template.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): author INTENT.template.md PI-brief skeleton`
