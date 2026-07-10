# Sync onboarding docs to needs-pi-review start

**Goal**: Update umbod docs so a reader learns that a freshly-init'd topic starts in `needs-pi-review` and is not wake-eligible until the PI acks (or edits intent/inbox).
**Pre-conditions**:
- [ ] Own task branch off `main` HEAD (independent of L1 — touches only `.md` docs).
**Success Gates**:
- ⬜ [static] `docs/cli.md` `umbod init` Behavior section states the topic starts in `needs-pi-review` and is not pickable until PI `ack` / intent-edit auto-flip.
- ⬜ [static] No prose in `SKILL.md`, `references/cycle-protocol.md`, `references/folder-spec.md` asserts a fresh/init'd topic is `active` or immediately pickable.
- ⬜ [static] Relative markdown links in touched files still resolve (no broken paths introduced).
**References**: `docs/cli.md` `umbod init` section (~L220-259, Behavior ~L226-239); `SKILL.md` "Cycle protocol overview" (~L46-56); `references/cycle-protocol.md`; `references/folder-spec.md` §3 STATUS schema — the existing "LLM classification: which sub-state of needs-pi-review" line is about post-cycle classification and is UNAFFECTED (do not edit).

## Step 1: Sync onboarding docs
**Goal**: Bring the prose in line with the new init start state.
**Implementation Logic**:
Edit `scripts/umbod/docs/cli.md` `umbod init` Behavior section to add: the scaffolded topic starts in `needs-pi-review` (not `active`); it is not surfaced by `umbod next`/`wake` until the PI runs `umbod ack` (→ `pi-reviewed`) or edits INTENT/INBOX (auto-flip `needs-pi-review → active` at wake). Then sweep `SKILL.md` (cycle-protocol overview), `references/cycle-protocol.md`, and `references/folder-spec.md`: where prose implies a fresh topic is immediately `active`/pickable, correct it; where init/onboarding is described, add the needs-pi-review gate. Correct only where asserted — do not restructure docs, and leave the folder-spec §3 LLM-classification note untouched. House doc voice; no emoji.
**Deliverables**: `scripts/umbod/docs/cli.md` (init Behavior note); minimal edits to `SKILL.md`, `references/cycle-protocol.md`, `references/folder-spec.md` where the init start state is described.
**Consistency Checks**: `grep -q "needs-pi-review" scripts/umbod/docs/cli.md` (expected: PASS)
**Commit**: `docs(umbod-init-start-status): document needs-pi-review as the init start state`
