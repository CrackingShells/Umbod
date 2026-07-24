# patterns/cli/folder/git-discipline docs

**Goal**: Remove `--worklog` from the reference/CLI docs and describe editing the cycle WORKLOG in place, written as if always intended.
**Pre-conditions**:
- [ ] Leaf `safety_gates` merged (final contract fixed)
- [ ] On a task branch cut from the current integration tip
**Success Gates**:
- ⬜ No `--worklog` flag, synopsis, example, or scratch-file guidance remains in these docs
- ⬜ `docs/cli.md` finish-cycle synopsis/flags/exit-codes reflect the flag-free command
- ⬜ folder-spec and git-discipline no longer imply finish-cycle *creates* WORKLOG or that the close commit *first* stages it
- ⬜ No meta-discourse
**References**: [plan Docs section](../../../../../../.claude/plans/abundant-riding-squid.md) — target model + affected lines

## Step 1: umbod-patterns.md and docs/cli.md
**Goal**: Drop the flag + temp-file convention from the LLM cookbook and CLI reference.
**Implementation Logic**:
In `skills/umbod/references/umbod-patterns.md` (91, 175, 188/198/208/215/234, 218-219): rewrite the "own `cycles/cycle-NNN/`" guidance to "edit `cycles/cycle-NNN/WORKLOG.md` in place; finish-cycle seals it"; delete all `--worklog /tmp/...` examples from the finish-cycle invocations and the "write to a temp file first" paragraph.
In `scripts/umbod/docs/cli.md` (1008, 1016, 1056, 1072, 1091): remove the `--worklog <path>` synopsis line, its flags-list entry, the worklog-file exit-code clause, and the example flag; keep the WORKLOG-as-output prose accurate (finish-cycle seals it).
**Deliverables**: `skills/umbod/references/umbod-patterns.md`, `skills/umbod/scripts/umbod/docs/cli.md` — flag-free, in-place-model prose/examples.
**Consistency Checks**: `test -z "$(grep -rn -- '--worklog' skills/umbod/references/umbod-patterns.md skills/umbod/scripts/umbod/docs/cli.md)"` (expected: PASS)
**Commit**: `docs(umbod): drop --worklog from patterns and CLI reference; document in-place WORKLOG`

## Step 2: folder-spec.md and git-discipline.md
**Goal**: Correct the "finish-cycle writes WORKLOG" / close-commit-staging framing.
**Implementation Logic**:
In `skills/umbod/references/folder-spec.md` (326): describe WORKLOG.md as created writable at begin-cycle and sealed by finish-cycle (not first written by finish-cycle).
In `skills/umbod/references/git-discipline.md` (160): correct the close-commit row so it doesn't imply WORKLOG.md is first staged only at close (it is tracked from begin-cycle; the close commit stages its final sealed state alongside HANDOFF/ARTIFACTS). No meta-discourse.
**Deliverables**: `skills/umbod/references/folder-spec.md`, `skills/umbod/references/git-discipline.md` — corrected lifecycle framing.
**Consistency Checks**: `grep -n worklog skills/umbod/references/folder-spec.md skills/umbod/references/git-discipline.md` (expected: PASS)
**Commit**: `docs(umbod-refs): correct WORKLOG lifecycle framing in folder-spec and git-discipline`
