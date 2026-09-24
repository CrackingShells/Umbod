# Verify Integrated

**Goal**: One adversarial verifier attacks both level-1 leaves on the integrated tree, including the seam between them, and returns findings rather than an all-clear.
**Pre-conditions**:
- [ ] `list_command` and `discover_parallel_walk` both merged `--no-ff` into the integration branch, and the coordinator's seam review is done (quick-ref count, help_smoke 27, both e2e blocks present, combined `regen_docs --check` green)
**Success Gates**:
- ⬜ A findings list is returned in which every item carries a reproduction (command + observed vs expected), or an explicit statement of each attack below and why it failed to break the change
- ⬜ Every CONFIRMED finding is either fixed on the integration branch (as a `fix(...)` commit) or recorded under Gotchas as accepted, with the coordinator's rationale
**References**: [Campaign Gotchas](../README.md) — the locked design the verifier checks fidelity against; [list_command](../list_command.md), [discover_parallel_walk](../discover_parallel_walk.md) — the leaf specs

## Step 1: Adversarial review of `list` and the parallel `discover`
**Goal**: Find what is wrong, assuming something is.
**Implementation Logic**:
Dispatch ONE read-only verifier (Sonnet 5) against the integration worktree (no `isolation: "worktree"` — that would base from `main`, not the integrated HEAD). Hard git guardrail: no `stash`, `checkout`, `restore`, `reset`, `merge`, `rebase`, `commit`; compare history with `git show <rev>:<path>`. Scratch fixtures live in the verifier's own temp dir with its own `UMBOD_CONFIG_DIR`. Attack list:
`list` — (a) `needs-you` double counting, soft vs hard questions, legacy stored `blocked` vs derived overlay, paused and closed; (b) does one malformed STATUS.md or QUESTIONS.md abort the whole list, or leak into a neighbour's row; (c) `(here)` through relative, symlinked and trailing-slash registry paths, and from a cwd that is a subdir of a project; (d) JSON nulls vs absent keys, `current` correctness, sort order; (e) `umbod status`, `umbod show`, and `umbod project --json` byte-identical to the v0.9.2 binary on the same fixture (build v0.9.2 from `git show v0.9.2:` or use the tag in a scratch clone).
`discover` — (f) candidate-set parity vs the v0.9.2 binary on a real, large tree (e.g. `~/Documents`): diff the stdout of both binaries; (g) root symlink, root dot-dir, permission-denied subtrees, `./` stripping, sort stability across 10 repeated `-j 8` runs; (h) progress bytes leaking to stdout, to `--json`/`--format llm`, or to non-TTY stderr — and on a real TTY (`script -q /dev/null umbod discover ... --recursive`), is the line cleared before the result and after an early error; (i) `-j 0` exit code 8, `-j 1` behaviour, `available_parallelism` failure fallback reasoning.
Seam — (j) `docs/cli.md` quick reference, §9 ordering, and the Contents list agree with `umbod --help`.
Instruct: "Assume something is wrong and find it. An all-clear without having genuinely run each attack is a failed review."
**Deliverables**: none in-repo — a verifier report returned to the coordinator; any accepted-risk notes appended to the campaign Gotchas
**Consistency Checks**: `! cargo test --no-fail-fast 2>&1 | grep -q "test result: FAILED"` (expected: PASS)
**Commit**: `docs(roadmap): record integrated verification outcome for v0.10.0`
