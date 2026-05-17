# End-to-end walkthrough on a low-stakes topic

**Goal**: Drive the full asymmetric-async loop end-to-end on a real but low-stakes topic. Mirrors the design plan's verification walkthrough section.
**Pre-conditions**:
- [ ] Branch `task/walkthrough-verification` from `milestone/working-async-skill`
- [ ] All P1+P2+P3 amendment-A1 leaves done (impl + docs + tests reflect post-A1 design)
- [ ] All original campaign leaves done (cli/* + skill_content/* + integration/precommit_hook + integration/existing_skill_xrefs)
- [ ] Pre-flight: `cargo build --release` clean; `wkas` on PATH
- [ ] Fresh sandbox at `tests/test_2/` (the prior `tests/test_1/` reproduced the pre-A1 drift; do not reuse)
**Success Gates**:
- ✅ All 12 verification steps from the design plan pass on the chosen topic
- ✅ `wkas init <slug>` makes `__threads__/<slug>/INTENT.md` accessible at the project-root path on main; PI edits the file in place at that path; subsequent `wkas ack` commits with `pi-ack(<slug>):`
- ✅ `git checkout cycle/<topic>/<NNN>` reproduces any cycle exactly
- ✅ Cycle dirs are byte-for-byte unchanged after later cycles execute
- ✅ State transitions match the FSM exactly (no illegal transitions observed)
- ✅ A KT-style report capturing wins, surprises, and follow-ups is produced under `__reports__/`
**References**: [R01 §Verification walkthrough (12 steps)](../../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md), [R02 gap analysis](../../../../../__reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md), [R03 architecture](../../../../../__reports__/A1/working_async_pi_workflow_drift/01-architecture_v0.md)

---

## Step 1: Choose a low-stakes topic and run the walkthrough

**Goal**: Drive cycles on a real topic to expose any integration gaps that unit tests missed.

**Implementation Logic**:
1. Pick a low-stakes topic (e.g., `weekly-arxiv-protein-folding-scan` or similar — should be something the user actually cares about, low enough stakes that wrong output doesn't hurt).
2. Project root: `/Users/hacker/Documents/explore/async_work_style/` (or a fresh project — choose at execution time).
3. Walk the 12 verification steps from R01:
   1. Project init (`git init` + create `__threads__/`, `__reports__/`)
   2. Topic creation: `wkas init <slug>`; PI fills INTENT, optionally seeds INBOX
   3. Cold-start cycle (cycle-000): manually invoke the LLM (or schedule), expect produced report + cycle dir + `state: needs-pi-review`
   4. PI-steering cycle (cycle-001): PI appends to INBOX with `re: cycle-000`; verify next wake auto-flips and cycle-001 produces v1 of its report
   5. Roadmap promotion (cycle-002): invoke `managing-roadmaps`, verify finish-cycle calls `dirtree-rdm`
   6. Hard-block cycle: LLM uses `wkas ask`, verify `state: blocked`
   7. Auto-unblock: PI answers in QUESTIONS.md, verify next wake resumes
   8. Multi-topic round-robin: create second topic with priority `high`, verify selection
   9. Escalation: trigger a promote-to-Code condition, verify `state: needs-pi-review` with `escalation_reason`
   10. Honesty contract spot-check: read latest report, verify `[source:]`/`[assumption:]` tags + uncertainty section
   11. Resolution proposal + close: LLM proposes resolution, PI runs `wkas close`
   12. Replay-from-git: `git checkout cycle/<slug>/001` reproduces cycle-001 state
4. As issues surface during the walkthrough: open `wkas ask` questions for design decisions, log issues as INBOX entries on the meta-topic, fix bugs in CLI as separate commits on `task/walkthrough-verification`.

**Deliverables**: A `__reports__/working_async_skill_e2e/00-walkthrough_v0.md` report capturing each verification step's outcome (✓ / ✗ + remediation), plus any code fixes committed on the task branch. The walkthrough report is the artifact, not Rust source.
**Consistency Checks**: `test -s __reports__/working_async_skill_e2e/00-walkthrough_v0.md && test $(git tag --list 'cycle/*' | wc -l) -gt 0` (expected: PASS)
**Commit**: `test(working-async): end-to-end walkthrough on <topic-slug>`

---

## Step 2: Knowledge transfer report

**Goal**: Capture what was learned for future reference.

**Implementation Logic**:
1. Author `__reports__/working_async_skill_e2e/01-knowledge_transfer_v0.md` per the existing `writing-reports` skill's KT template.
2. Sections: wins (what worked), pain points (what was awkward), root causes (where the design needs revision), next-cycle changes (small follow-ups to file as new tasks or amendments).
3. If significant gaps surface: file an amendment to this roadmap per `managing-roadmaps`'s amendment workflow.

**Deliverables**: `__reports__/working_async_skill_e2e/01-knowledge_transfer_v0.md`.
**Consistency Checks**: `test -s __reports__/working_async_skill_e2e/01-knowledge_transfer_v0.md` (expected: PASS)
**Commit**: `docs(working-async): capture knowledge transfer from end-to-end walkthrough`
