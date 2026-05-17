# Fire cycle-4 walkthrough on test_3/crp

**Goal**: Fire cycle-4 on `tests/test_3` (topic `crp`) with the redesigned `wkas`, capture the stream, and produce an analysis that confirms the campaign's top-level success gates against the cycle-003 baseline.
**Pre-conditions**:
- [ ] Every implementation leaf in the campaign is `done`
- [ ] `cargo test --release` is green across `wkas`
- [ ] `wkas` rebuilt: `cd skills/working-async/scripts/wkas && cargo build --release`
- [ ] `tests/test_3` working tree is clean on `topic/crp`
- [ ] `tests/_tools/wkas-mcp-config.json` exists and reproduces the cycle-3 MCP restriction
**Success Gates**:
- ⬜ `tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl` exists and is non-empty
- ⬜ `tests/test_3/__reports__/working_async_skill_e2e/cycle-004.analysis.md` exists, produced by `analyze_cycle_stream.py`
- ⬜ The stream contains zero `--no-verify` git invocations
- ⬜ The stream contains a `git merge` (or merge commit) propagating the closed cycle to `main`
- ⬜ The verifier sub-agent's child tool calls include at least one `git diff --stat` or `wkas diff`, and the verdict block in HANDOFF carries the structured-evidence lanes from the rewritten mandate
- ⬜ A side-by-side note in `__reports__/wkas_ux/` summarizes cycle-4 vs. cycle-3 against the four frictions named in the cycle-003 analysis
**References**: [R01 Project README firing template](../../../../../../README.md) — `claude --print` invocation; [R02 analyze_cycle_stream.py](../../../../../../tests/_tools/analyze_cycle_stream.py) — stream analyzer; [R03 cycle-003 analysis](../../../../../../tests/test_3/__reports__/working_async_skill_e2e/cycle-003.analysis.md) — baseline

## Step 1: Fire cycle-4 against tests/test_3/crp

**Goal**: Run the canonical firing command, capture the JSONL stream, commit the stream artifact.

**Implementation Logic**:
From the project root: set `CYCLE_N=004`, `SANDBOX=tests/test_3`, `PROJECT_ROOT=<absolute>`, `MCP_CONFIG=$PROJECT_ROOT/tests/_tools/wkas-mcp-config.json`. Export PATH to include the rebuilt `wkas` binary. `cd $SANDBOX && git checkout topic/crp`. Invoke the `claude --print` command from the project README's "Fire a walkthrough cycle" section verbatim, with `--allowedTools` matching cycle-3 (Read/Edit/Write, Bash(wkas|git|cargo|colgrep), Agent/Task, WebFetch/WebSearch, the three MCP namespaces). Output streams to `tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl` via `tee -a`. The command may run multiple minutes; do not interrupt.

**Deliverables**: `tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl` (new file — cycle-4 stream JSONL).
**Consistency Checks**: `test -s tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl && grep -c '"type":"result"' tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl` (expected: PASS)
**Commit**: `test(working-async): capture cycle-4 walkthrough stream on test_3/crp`

## Step 2: Analyze cycle-4 and write the comparison report

**Goal**: Produce the analysis report and a side-by-side comparison against cycle-003, confirming each campaign success gate is met.

**Implementation Logic**:
Run `python3 tests/_tools/analyze_cycle_stream.py tests/test_3/__reports__/working_async_skill_e2e/cycle-004.stream.jsonl --out tests/test_3/__reports__/working_async_skill_e2e/cycle-004.analysis.md`. Read the resulting analysis. Author a comparison note at `__reports__/wkas_ux/<next-id>-cycle_004_redesign_validation_v0.md` following the existing `wkas_ux/` frontmatter pattern: list each of the four cycle-003 frictions (L3 gate × pre-commit deadlock, `wkas validate --json` exit code, verifier under-scoping, colgrep permission denials) and state cycle-4's status on each — fixed / partially fixed / still open. Update `__reports__/wkas_ux/README.md` to add the new row.

**Deliverables**: `tests/test_3/__reports__/working_async_skill_e2e/cycle-004.analysis.md` (analyzer output); `__reports__/wkas_ux/<next-id>-cycle_004_redesign_validation_v0.md` (comparison report — frontmatter `type: notice`; sections "Friction status table", "Stream-level evidence", "Open follow-ups"); `__reports__/wkas_ux/README.md` (row added).
**Consistency Checks**: `test -s tests/test_3/__reports__/working_async_skill_e2e/cycle-004.analysis.md && test -s __reports__/wkas_ux/*-cycle_004_redesign_validation_v0.md && grep -c "cycle-4 vs cycle-3" __reports__/wkas_ux/*-cycle_004_redesign_validation_v0.md` (expected: PASS)
**Commit**: `docs(wkas_ux): cycle-4 analysis and redesign-validation comparison`
