# Fix Canon Path Typo

**Goal**: Correct the stale `__canons__/umbod-output-ux/` reference in a doc comment to the real `wkas-output-ux/` directory.
**Pre-conditions**:
- [ ] `skills/umbod/scripts/umbod/src/ux/render/human.rs:6` still reads `umbod-output-ux` (pre-existing rename drift, unrelated to any other leaf in this campaign)
**Success Gates**:
- ⬜ `grep -q 'wkas-output-ux' skills/umbod/scripts/umbod/src/ux/render/human.rs` passes and no reference to `umbod-output-ux` remains in that file
**References**: `__reports__/umbod-cli/03-reopen_refused_code_and_canon_path_v0.md` — bug B, confirmed via `git show HEAD:.../human.rs` against the five correctly-spelled sibling references

## Step 1: Fix the stale canon path reference
**Goal**: Make the module doc comment cite the real canon directory.
**Implementation Logic**:
Line 6 of `src/ux/render/human.rs`'s module doc comment cites `__canons__/umbod-output-ux/00-tokens_v0.md` — the actual directory in this repo is `__canons__/wkas-output-ux/`. Five other files already use the correct spelling (`src/ux/render/doc.rs:31`, `src/ux/json.rs:152`, `src/ux/text.rs:5`, `src/commands/llm/inbox_ack.rs:334`, `src/commands/pi/show.rs:290`) — this is pure rename-drift cleanup, one word, no behavior change. If you find any other `umbod-output-ux` reference anywhere else in `src/`, fix it too and report it as a bonus finding rather than silently expanding scope.
**Deliverables**: `src/ux/render/human.rs` (doc comment, line 6: `umbod-output-ux` → `wkas-output-ux`)
**Consistency Checks**: `grep -q 'wkas-output-ux' skills/umbod/scripts/umbod/src/ux/render/human.rs` (expected: PASS)
**Commit**: `fix(ux): correct stale canon path in human.rs doc comment`
