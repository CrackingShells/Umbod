# Discover Parallelism Findings

**Goal**: Measure whether the parallel walk is actually faster and whether `min(4, CPUs)` is the right default, on real trees, and record it as a findings report.
**Pre-conditions**:
- [x] `discover_parallel_walk` merged into the integration branch; `cargo build --release` done at the integration worktree crate path
- [x] A v0.9.2 binary built from the `v0.9.2` tag in a scratch location (never overwrite the PI's installed binary)
**Success Gates**:
- ✅ `__reports__/umbod-cli/06-discover_parallel_walk_findings_v0.md` exists, follows the writing-reports findings type, and contains a table of median wall time (5 warm-cache runs) per setting: v0.9.2, `-j 1`, `-j 2`, `-j 4`, `-j 8`, for at least `~/Documents`
- ✅ The report states the tree size (dirs visited), machine core count, cache condition (warm; cold not measurable without sudo `purge`), and the run-to-run spread
- ✅ The report records `diff` of v0.9.2 vs `-j 4` stdout on the same tree as empty (real-tree parity), or the diff itself if not
- ✅ If `-j 4` is not the best-or-within-noise setting, the report says so and the coordinator adjudicates a `perf(discover)` default change in a follow-up commit
**References**: [discover_parallel_walk](../discover_parallel_walk.md) — the jobs default being tested; writing-reports skill — findings report format

## Step 1: Benchmark and write the findings report
**Goal**: Replace "parallel should be faster" with numbers.
**Implementation Logic**:
Coordinator-run (a timing loop plus a write-up costs less than briefing an agent). `hyperfine` is not installed, so use bash: one untimed warm-up run per setting, then 5 runs with `TIMEFORMAT=%R; time (umbod discover <tree> --recursive >/dev/null 2>&1)`, take the median. Run each binary with a scratch `UMBOD_CONFIG_DIR` so nothing touches the real registry, and never pass `--confirm`. Count dirs visited once (e.g. `find <tree> -type d -not -path '*/.*' | wc -l` as an approximation, stating it is approximate because it does not prune `__threads__`). Parity: `diff <(v092 discover <tree> --recursive) <(new discover <tree> --recursive -j 4)`.
**Deliverables**: `__reports__/umbod-cli/06-discover_parallel_walk_findings_v0.md` — timing table, method, parity result, recommendation on the default
**Consistency Checks**: `test -s __reports__/umbod-cli/06-discover_parallel_walk_findings_v0.md` (expected: PASS)
**Commit**: `docs(umbod-cli): round 06 discover parallel walk timing and parity findings`
