# Verifier-mandate rewrite

**Goal**: Rewrite `verifier-mandate.md` and the `cycle-protocol.md` §6 dispatch directive so the verifier sub-agent is positioned as a senior reviewer holding a bar, runs bounded enumeration of the cycle's touched files, and is dispatched via a verbatim skill-reference directive that mirrors the honesty-contract §4 pattern.
**Pre-conditions**:
- [ ] `skills/working-async/references/honesty-contract.md` §4 reviewed as the pattern to mirror
- [ ] `skills/working-async/references/verifier-mandate.md` current text reviewed
- [ ] `skills/working-async/references/cycle-protocol.md` §6 dispatch paragraph identified
**Success Gates**:
- ⬜ Rewritten `verifier-mandate.md` reads as a standalone product
- ⬜ §3 no longer carries strict/loose tier labels; INBOX-ack coverage and INTENT alignment are both load-bearing, with INTENT drift acceptable when explicitly documented
- ⬜ §4 verdict block enumerates structured evidence lanes (inbox coverage, intent tracking, work depth)
- ⬜ §5 carries a canonical ~600-char dispatch directive in a verbatim block; no inline rule duplication
- ⬜ `cycle-protocol.md` §6 paragraph points to the §5 directive verbatim, no longer names artifact paths itself
**References**: [R01 honesty-contract.md §4](../../skills/working-async/references/honesty-contract.md) — dispatch-directive shape to mirror; [R02 verifier-mandate.md](../../skills/working-async/references/verifier-mandate.md) — current text; [R03 cycle-protocol.md §6](../../skills/working-async/references/cycle-protocol.md) — current dispatch paragraph

## Step 1: Rewrite verifier-mandate.md end-to-end

**Goal**: Replace the mandate text so the verifier reads as a senior reviewer that judges inbox coverage, intent tracking, and depth-of-work — not as a checklist runner.

**Implementation Logic**:
Replace `skills/working-async/references/verifier-mandate.md` content end-to-end. The new sections, in order:
- §1 "Why a verifier" — single paragraph framing the verifier as the senior reviewer holding a bar before work escalates to the PI. Three axes named: (a) coverage of acknowledged INBOX items, (b) alignment with topic INTENT (drift acceptable when documented in worklog or handoff), (c) work depth — verifier is uncomfortable signing off on shallow work, fabricated progress, or "we'll do it next cycle" hand-waves on things the cycle owed.
- §2 "Mandate" — what the verifier does and does not do. Required: read evidence, run bounded enumeration of the cycle's touched files (one `git diff --stat` or `wkas diff`), produce a verdict block. Forbidden: execute work, edit any file, open-ended research (no web fetches, no codebase-wide search beyond the cycle's footprint).
- §3 "What to inspect" — flat list, no tier labels. INBOX.md and the cycle's inbox-ack record (visible in WORKLOG entries and inbox-consumed file). INTENT.md. Prior cycle HANDOFF.md. Current cycle WORKLOG.md. The full touched-file set the verifier derives itself.
- §4 "Verdict block" — required shape with structured evidence lanes named: inbox-coverage (each acknowledged item paired with the artifact responding to it), intent-tracking (aligned | drift-documented at <file:line> | drift-silent), work-depth (paragraph on whether the work goes deep enough or whether the verifier sees corners cut), recommended-action.
- §5 "Dispatch directive" — verbatim block mirroring honesty-contract.md §4 shape. ~600 chars. Tells the sub-agent to read `verifier-mandate.md` end-to-end, derive its inputs from §3, return the verdict block from §4. Two-sentence trailing note explains this is a dispatch directive, not an inline rule copy, and char-count stability is the signal that nobody paraphrased.
Drop the old §7 cost-discipline paragraph — it forbids the bash call the verifier needs. The bar is set by mindset, not by a tool-budget cap.

**Deliverables**: `skills/working-async/references/verifier-mandate.md` (full rewrite — exports `§1 Why a verifier`, `§2 Mandate`, `§3 What to inspect`, `§4 Verdict block` with named lanes `inbox-coverage` / `intent-tracking` / `work-depth` / `recommended-action`, `§5 Dispatch directive` with the verbatim block).
**Consistency Checks**: `grep -c "senior reviewer" skills/working-async/references/verifier-mandate.md && grep -c "inbox-coverage" skills/working-async/references/verifier-mandate.md && grep -c "intent-tracking" skills/working-async/references/verifier-mandate.md && grep -c "work-depth" skills/working-async/references/verifier-mandate.md` (expected: PASS)
**Commit**: `docs(working-async): rewrite verifier-mandate as senior-reviewer mindset`

## Step 2: Replace cycle-protocol.md §6 dispatch paragraph

**Goal**: Repoint the cycle-protocol's verifier-dispatch instruction at the new §5 directive in `verifier-mandate.md` and stop having the dispatcher name artifact paths inline.

**Implementation Logic**:
Locate the "Verifier dispatch" paragraph in `skills/working-async/references/cycle-protocol.md` §6. Replace with a single short paragraph: dispatcher pastes the canonical directive from `verifier-mandate.md` §5 verbatim, filling only `<topic>` and `<N>`; the verifier derives its own input set (including the touched-file enumeration) per the mandate; the verdict goes into HANDOFF.md verbatim, and a non-aligned verdict shapes the outcome flag without gating finish-cycle.

**Deliverables**: `skills/working-async/references/cycle-protocol.md` (§6 paragraph replaced — the new paragraph names `verifier-mandate.md §5`, removes mentions of artifact paths being dispatcher-supplied, keeps the existing "verdict into HANDOFF, signal not gate" semantics).
**Consistency Checks**: `grep -A 3 "Verifier dispatch" skills/working-async/references/cycle-protocol.md | grep -c "verifier-mandate.md"` (expected: PASS)
**Commit**: `docs(working-async): pin verifier dispatch directive to verifier-mandate §5`
