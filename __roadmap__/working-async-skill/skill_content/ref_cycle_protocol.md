# ref_cycle_protocol

**Goal**: Author `references/cycle-protocol.md` — the per-cycle script the LLM runs on every wake, expressed as a tight ordered procedure that delegates to `wkas` for all structural concerns.
**Pre-conditions**:
- [ ] Branch `task/ref-cycle-protocol` from `milestone/working-async-skill`
- [ ] `skill_md` leaf scaffolded the references directory
**Success Gates**:
- ✅ `references/cycle-protocol.md` exists, ~150–250 lines
- ✅ Documents the 6-step protocol: (0) topic selection via wake, (1) wake-up manifest read order, (2) hard-block check, (3) decide, (4) execute (delegating to sub-agents + verifier), (5) finish-cycle
- ✅ Cycle is bounded (cap on tool calls / wall time); the protocol surfaces this discipline
- ✅ Pointers to `verifier-mandate.md` for the verifier's prompt template, and to `wkas-cli.md` for command details
- ✅ Lists the four cycle outcomes with what each implies for STATUS update
**References**: [R01 §cycle-protocol.md / §The per-cycle script](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author cycle-protocol.md

**Goal**: Write the procedure.

**Implementation Logic**:
1. Sections (in order):
   - **The principle**: LLM owns *content*; `wkas` owns *structure*. The cycle is a 6-step pipeline; each structural step is a single `wkas` invocation.
   - **Step 0 — Topic selection**: run `wkas wake`. CLI handles enumeration, auto-flips, ranking, worktree switch. Output: chosen topic, branch, manifest paths, auto-flips applied. If `no_eligible_topic`, exit cleanly.
   - **Step 1 — Wake-up manifest** (deterministic, bounded read order):
     1. `STATUS.md` — full
     2. `INTENT.md` — full (revisions are PI signal)
     3. `QUESTIONS.md` — full
     4. `INBOX.md` — full
     5. `cycles/cycle-(N-1)/HANDOFF.md` — full (null if first cycle)
     6. `cycles/cycle-(N-1)/WORKLOG.md` — for continuity reasoning only
     7. Latest report (if any) under `__reports__/<topic>/`
     8. Roadmap leaves referenced in last HANDOFF — frontmatter only
     9. `wkas diff` output — precise diffs of PI edits since last cycle
   - **Step 2 — Hard-block + begin-cycle**: run `wkas begin-cycle <topic>`. CLI auto-checks hard-block; if blocked, exit via `wkas finish-cycle --outcome blocked-on-questions`. Otherwise proceeds; CLI snapshots PI files.
   - **Step 3 — Decide**: classify situation:
     - First cycle → optionally produce an analysis-style report scoping the work
     - PI revised INTENT (visible in `wkas diff`) → integrate the scope change
     - INBOX has new entries → file each (next-cycle work / new question via `wkas ask` / acknowledged-no-action), then `wkas inbox-ack` to record consumption
     - Promote-to-Code trigger met → `wkas finish-cycle --outcome escalated --escalation-reason "..."`, exit
   - **Step 4 — Execute**: bounded cycle (cap on tool calls / wall time). **Delegate substantive work to sub-agent threads.** Always produce at least one stakeholder-reviewable report following the `writing-reports` skill's taxonomy; the agent chooses the type per outcome. **Before finishing, dispatch the verifier sub-agent** per `verifier-mandate.md`; include its verdict in HANDOFF.
   - **Step 5 — Finish-cycle**: run `wkas finish-cycle` with all required args. CLI handles drift check, immutable cycle file writes, STATUS update per cadence policy, optional roadmap update via `dirtree-rdm`, final commit + tag.
   - **Cycle outcomes** — table:
     | Outcome | When to use | What the CLI does to STATUS |
     |---|---|---|
     | `open` | Routine cycle done, more work next time | per cadence: per-cycle → needs-pi-review; on-milestones → stay active. Increments stall counter unless resolution-shaped signal seen. |
     | `proposed-resolution` | LLM judges topic complete | needs-pi-review + `proposed_resolution: true`. PI confirms via `wkas close`. |
     | `blocked-on-questions` | Open Q in QUESTIONS.md | state → blocked. |
     | `escalated` | Promote-to-Code trigger | needs-pi-review + `escalation_reason`. |
   - **Bounds discipline**: cap tool calls per cycle (configurable, default ~50); wall time cap (default 30 min). Exceed → exit with `outcome: open` plus a WORKLOG note.

**Deliverables**: `skills/working-async/references/cycle-protocol.md` (~150–250 lines).
**Consistency Checks**: `test $(grep -c '^## ' skills/working-async/references/cycle-protocol.md) -ge 6 && grep -q 'wkas wake' skills/working-async/references/cycle-protocol.md && grep -q 'wkas finish-cycle' skills/working-async/references/cycle-protocol.md` (expected: PASS)
**Commit**: `feat(working-async): write cycle-protocol reference`
