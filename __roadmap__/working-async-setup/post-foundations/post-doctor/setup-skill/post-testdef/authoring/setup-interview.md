# setup-interview Reference

**Goal**: Author `references/setup-interview.md` — the elicitation script, question bank, PI-ownership guardrail, draft-and-confirm flow, fresh-vs-mid-flight probe, and cadence→schedule map.
**Pre-conditions**:
- [ ] `test-definition.md` (B-0) is done — the assumed-intent and topic-state scenarios scope the question bank
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `skills/working-async-setup/references/setup-interview.md` exists; if > 100 lines it carries a table of contents [static]
- ⬜ It contains the five-row interview (topic+slug, INTENT, INBOX seed [default empty], cadence+time, priority), the cadence→cron table, and the fresh-vs-mid-flight probe (`wkas show`/`wkas status` before authoring INTENT) [static]
- ⬜ It states the guardrail: `_errands` offered as a low-ceremony option but never pre-selected; "unclear" → ask, never default (assumed-intent hazard) [static]
**References**: [KT usd-bio v1 §Artifacts A–C, F](/Users/hacker/Documents/explore/async_work_style/__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — interview table, cadence→cron map, INTENT skeleton, the topic-state probe · [Approved plan §A1, A4, A5](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the PI-OWNED elicitation steps and the draft-and-confirm rule · [folder-spec §9 `_errands`](/Users/hacker/Documents/explore/async_work_style/skills/working-async/references/folder-spec.md)

## Step 1: Author the elicitation script and question bank

**Goal**: Write the interview's question bank, the cadence→cron table, and the self-containment rule.

**Implementation Logic**:
Create `references/setup-interview.md`. Transcribe (verbatim from KT artifact A) the five elicited inputs as a question bank: (1) first topic + slug + one-line purpose — `_errands` offered as a catch-all, never pre-selected; (2) INTENT: mandate scope · boundaries · deliverables · done-definition · context-to-embed; (3) INBOX seed — default empty; (4) cadence + run-time in local TZ; (5) priority (default normal). Include the cadence→cron table (KT artifact B: every weekday `0 H * * 1-5`, Mon/Wed/Fri `0 H * * 1,3,5`, twice-weekly `0 H * * 1,4`, weekly `0 H * * 1`). State the self-containment principle: external context (e.g. macOS Reminders backlog) is pasted verbatim into INTENT/INBOX because autonomous runs cannot reach it. Add a TOC if the file exceeds 100 lines.

**Deliverables**: `skills/working-async-setup/references/setup-interview.md` (question bank for the 5 inputs; cadence→cron table; self-containment rule; TOC if >100 lines)
**Consistency Checks**: `grep -qiE 'errands' skills/working-async-setup/references/setup-interview.md && grep -qE '0 H \* \* 1-5' skills/working-async-setup/references/setup-interview.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): author setup-interview question bank and cadence map`

## Step 2: Author the guardrail, draft-and-confirm, and fresh-vs-mid-flight probe

**Goal**: Encode the PI-ownership guardrail, the transcribe-and-confirm flow, and the topic-state probe.

**Implementation Logic**:
Add to `references/setup-interview.md`: the PI-ownership guardrail (the LLM elicits, the PI owns content; at most the LLM transcribes a PI-dictated draft and the PI confirms — never invents topic/INTENT/cadence). The fresh-vs-mid-flight probe: run `wkas show <slug>` / `wkas status` before authoring INTENT to detect a topic that already has a closed cycle but an empty INTENT (the usd-bio `restart` ambiguity). State "unclear is a prompt to ask, not to default" as the binding rule. These directly defend the assumed-intent and topic-state-ambiguity hazards from the KT reports.

**Deliverables**: `skills/working-async-setup/references/setup-interview.md` (guardrail section; draft-and-confirm flow; `wkas show`/`wkas status` mid-flight probe)
**Consistency Checks**: `grep -qiE 'transcrib|dictat|confirm' skills/working-async-setup/references/setup-interview.md && grep -qE 'wkas show|wkas status' skills/working-async-setup/references/setup-interview.md` (expected: PASS)
**Commit**: `feat(wkas-async-setup): add PI-ownership guardrail and fresh-vs-mid-flight probe to setup-interview`
