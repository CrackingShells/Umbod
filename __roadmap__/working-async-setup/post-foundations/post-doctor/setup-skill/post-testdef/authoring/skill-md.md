# SKILL.md Orchestrator Spine

**Goal**: Author the terse `SKILL.md` orchestrator: frontmatter + the A0–A10 STRIPS action spine as a table-of-contents over the three references, with `[PI-OWNED]` steps flagged non-falsifiable on content.
**Pre-conditions**:
- [ ] `test-definition.md` (B-0) is done — the action spine must cover its scenarios
- [ ] `wkas doctor` (A-2) is live — A0 preflight references it
**Success Gates**:
- ⬜ `skills/working-async-setup/SKILL.md` exists; body < 500 lines; description is third-person and disambiguated from `working-async` [static]
- ⬜ SKILL.md encodes actions A0–A10 with falsifiable pre-/post-conditions for mechanical steps and explicit `[PI-OWNED]` flags on A1/A4/A5 whose gates are structural-only (the PI owns content correctness; the skill must elicit, never invent) [static]
- ⬜ References point exactly one level deep (`references/…`, `assets/…`); no bundled `.sh`; forward-slash paths only [static]
**References**: [Approved plan §The action spine](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — A0–A10 with their pre-/post-conditions and `[PI-OWNED]` tags; the guiding principle (LLM = enhanced keyboard) · [working-async SKILL.md](/Users/hacker/Documents/explore/async_work_style/skills/working-async/SKILL.md) — the terse-orchestrator style and the handoff target · [skill-creator] best-practices (<500 lines, refs one level deep, third-person description)

## Step 1: Author SKILL.md frontmatter and orchestrator body

**Goal**: Write the frontmatter (name/description) and the action-table body referencing the three references and the INTENT template.

**Implementation Logic**:
Create `skills/working-async-setup/SKILL.md`. Frontmatter: `name: working-async-setup` (must equal the folder name); a third-person, specific description that triggers on "set up working async in this project" and is disambiguated from `working-async` (the cycle-runner) — provisional now, optimized last in B-4. Body is a terse table-of-contents over the STRIPS spine, each action a row pointing at the reference that details it:

- A0 Preflight → `references/preflight.md`; A1 Setup interview `[PI-OWNED]` → `references/setup-interview.md`; A2 PI-branch config; A3 Workspace/topic init (`wkas init <slug>`); A4 INTENT authoring `[PI-OWNED]` → `assets/INTENT.template.md`; A5 INBOX seed `[PI-OWNED, conditional]`; A6 Commit PI files (`wkas ack`); A7 Routine prompt → `references/routine-prompt.md`; A8 Schedule (runtime-agnostic); A9 Run-once pre-approval; A10 Handoff to `working-async`.

Mechanical actions carry falsifiable pre-/post-conditions; A1/A4/A5 are flagged `[PI-OWNED]` with a one-line note that their structure is checkable but their content is the PI's and deliberately non-falsifiable. Keep the body < 500 lines and reference exactly one level deep.

**Deliverables**: `skills/working-async-setup/SKILL.md` (frontmatter `name`+`description`; A0–A10 action table; `[PI-OWNED]` flags on A1/A4/A5; links to `references/{setup-interview,routine-prompt,preflight}.md` and `assets/INTENT.template.md`)
**Consistency Checks**: `awk 'END{exit !(NR<500)}' skills/working-async-setup/SKILL.md && grep -q 'PI-OWNED' skills/working-async-setup/SKILL.md && grep -qE 'A[0-9]' skills/working-async-setup/SKILL.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): author SKILL.md orchestrator with A0–A10 STRIPS spine`

## Step 2: Encode the PI-ownership guardrail and structural-only gates

**Goal**: Make explicit in SKILL.md that the skill refuses to invent PI-creative inputs and that PI-OWNED gates check structure, not content.

**Implementation Logic**:
Add the guardrail section to SKILL.md: the LLM is an enhanced keyboard — it elicits topic/INTENT/INBOX/cadence and at most transcribes a PI-dictated draft for PI confirmation. State the structural-only post-conditions for the PI-OWNED actions verbatim from the plan: A1 → "every field has an explicit PI-confirmed answer" (not "a sensible default was chosen"); A4 → "required sections present and non-placeholder"; A5 → "INBOX matches the PI's explicit answer (empty if none)". "Unclear" is a prompt to ask, never to default. This is the spine the assumed-intent hazard is killed by.

WHY: the plan's non-negotiable principle is that the PI is the accountable author; without this section the skill could drift into inventing intent, which both KT reports flag as the v0 failure.

**Deliverables**: `skills/working-async-setup/SKILL.md` (guardrail section: elicit-not-invent rule; structural-only post-conditions for A1/A4/A5; "unclear → ask" rule)
**Consistency Checks**: `grep -qiE 'elicit|never invent|refuse' skills/working-async-setup/SKILL.md && grep -qiE 'structural|non-placeholder|explicit.*answer' skills/working-async-setup/SKILL.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): encode PI-ownership guardrail and structural-only PI gates in SKILL.md`
