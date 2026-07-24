# cycle-protocol + verifier-mandate docs

**Goal**: Make the two intent-bearing reference docs describe the in-place WORKLOG model accurately, written as if it had always been the design.
**Pre-conditions**:
- [ ] Leaf `safety_gates` merged (final contract fixed)
- [ ] On a task branch cut from the current integration tip
**Success Gates**:
- ⬜ No `--worklog` reference and no scratch-file guidance remain in these two docs
- ⬜ The verifier is documented as reading the live `cycles/cycle-N/WORKLOG.md` (now true)
- ⬜ No meta-discourse (no "previously/now", no migration narration)
**References**: [plan Docs section](../../../../../../.claude/plans/abundant-riding-squid.md) — writing guard + target model

## Step 1: Rewrite cycle-protocol.md and verifier-mandate.md
**Goal**: Align both docs to the in-place, begin-cycle-templated model.
**Implementation Logic**:
In `skills/umbod/references/cycle-protocol.md` (141, 231, 240): describe the WORKLOG as the writable file created at begin-cycle and authored in place during the cycle (the decide-step plan and any bound-exceeded note are written directly into `cycles/cycle-NNN/WORKLOG.md`); keep the mermaid node semantics but ensure they read as in-place authoring.
In `skills/umbod/references/verifier-mandate.md` (65, 89): state that the verifier reads the live `cycles/cycle-N/WORKLOG.md` running record before finish-cycle, and keep the prohibition on the verifier editing it.
Write everything as the standing design — no reference to the removed flag, the old copy-in, or any change.
**Deliverables**: `skills/umbod/references/cycle-protocol.md`, `skills/umbod/references/verifier-mandate.md` — updated prose describing in-place authoring; zero `--worklog`/scratch/meta-discourse mentions.
**Consistency Checks**: `test -z "$(grep -rn -- '--worklog\|scratch\|temp file' skills/umbod/references/cycle-protocol.md skills/umbod/references/verifier-mandate.md)"` (expected: PASS)
**Commit**: `docs(umbod-refs): describe in-place WORKLOG authoring in cycle-protocol and verifier-mandate`
