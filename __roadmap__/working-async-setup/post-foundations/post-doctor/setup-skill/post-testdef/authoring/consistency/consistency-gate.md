# SKILL.md ↔ References Consistency Gate

**Goal**: Gate the cross-consistency of the authored skill: every SKILL.md link resolves, and every `wkas` verb mentioned across the artifacts exists on the live CLI.
**Pre-conditions**:
- [ ] All five authoring leaves are done (SKILL.md + 3 references + INTENT template exist)
- [ ] `wkas` is on PATH and freshly built (so `--help` reflects the live surface)
**Success Gates**:
- ⬜ Every `references/…` and `assets/…` path referenced by SKILL.md resolves to an existing file [run] [static]
- ⬜ Every distinct `wkas <verb>` token across SKILL.md and the references passes `wkas <verb> --help` with exit 0 [run] [behavioral]
**References**: [Approved plan §A7 + §Three hazards](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — verb-drift killed by per-verb `--help` exit-code check · [dirtree-authoring §Dependency Signals](/Users/hacker/.claude/skills/managing-roadmaps/references/dirtree-authoring.md) — the verification-gate pattern · [wkas-patterns](/Users/hacker/Documents/explore/async_work_style/skills/working-async/references/wkas-patterns.md) — canonical verb list

## Step 1: Verify SKILL.md link integrity

**Goal**: Confirm every reference/asset link in SKILL.md points at a file that exists.

**Implementation Logic**:
Extract each `references/…` and `assets/…` path SKILL.md links to and assert the file exists under `skills/working-async-setup/`. A dangling link means an authoring leaf produced a different filename than SKILL.md expects — fail loudly so it is corrected before evals. This is the "parallel siblings produced cross-references → verify mutual consistency" check.

**Deliverables**: link-integrity verification over `skills/working-async-setup/SKILL.md` (no new skill file; this step records the check result in the leaf's worklog)
**Consistency Checks**: `for p in $(grep -oE '(references|assets)/[A-Za-z0-9._-]+' skills/working-async-setup/SKILL.md | sort -u); do test -f "skills/working-async-setup/$p" || { echo "MISSING $p"; exit 1; }; done` (expected: PASS)
**Commit**: `test(wkas-async-setup): verify SKILL.md reference and asset links resolve`

## Step 2: Verify every referenced wkas verb against the live CLI

**Goal**: Confirm no authored artifact mentions a `wkas` verb the installed binary lacks.

**Implementation Logic**:
Collect every distinct `wkas <verb>` token across SKILL.md and the three references and run `wkas <verb> --help`, asserting exit 0 for each. A non-zero exit means the artifacts encode a verb/flag the live CLI does not expose — the exact prompt↔CLI drift hazard (e.g. `wkas next --explain`, `wkas wake <slug>`). This gate makes the verb-drift hazard falsifiable at authoring time rather than at a 02:00 cron run.

**Deliverables**: verb-surface verification over `skills/working-async-setup/SKILL.md` + `references/*.md` (records pass/fail per verb in the leaf's worklog)
**Consistency Checks**: `for v in $(grep -ohE 'wkas [a-z][a-z-]+' skills/working-async-setup/SKILL.md skills/working-async-setup/references/*.md | awk '{print $2}' | sort -u); do wkas "$v" --help >/dev/null 2>&1 || { echo "UNKNOWN VERB $v"; exit 1; }; done` (expected: PASS)
**Commit**: `test(wkas-async-setup): validate referenced wkas verbs against live --help surface`
