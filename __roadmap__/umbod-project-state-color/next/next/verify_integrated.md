# Verify Integrated

**Goal**: One adversarial verifier attacks the integrated branch (both leaves and their seam) and returns findings with reproductions, not an all-clear.
**Pre-conditions**:
- [ ] `shared_summary_and_render` and `project_wiring` both merged `--no-ff` into the integration branch, and the coordinator's integration review is done (`list` and `project` read `state` from the same shared function)
**Success Gates**:
- ⬜ A findings list in which every item has a reproduction (command, observed vs expected), or, per attack below, what was run and why it failed to break the change [behavioral]
- ⬜ Every CONFIRMED finding is fixed on the integration branch (`fix(...)` commit, by the original implementer) or recorded under Gotchas as accepted, with the coordinator's rationale [static]
**References**: [Campaign Gotchas](../../README.md) — the locked design checked for fidelity; [shared_summary_and_render](../../shared_summary_and_render.md), [project_wiring](../project_wiring.md) — the leaf specs

## Step 1: Adversarial review of state-colored names
**Goal**: Find what is wrong, assuming something is.
**Implementation Logic**:
Dispatch ONE read-only verifier (Sonnet 5) against the integration worktree (no `isolation: "worktree"`: that bases from `main`, not the integrated HEAD). Git guardrail: no `stash`, `checkout`, `restore`, `reset`, `merge`, `rebase`, `commit`; compare history with `git show <rev>:<path>`. Scratch fixtures in the verifier's own temp dir with its own `UMBOD_CONFIG_DIR`; deleted on finish. Attacks:
(a) Guards defanged or tautological: re-inject one named mutation per guard G1–G5 in a scratch copy and confirm the guard goes red; flag any expected value derived from the code under test.
(b) Precedence on mixed projects (three or more states, ties between `blocked` and `stalled`, closed-only, paused+closed, zero topics).
(c) Overlay: hard vs soft open questions, answered/dismissed hard questions, legacy stored `blocked`, hard questions on `needs-pi-review`/`paused`.
(d) JSON: `state` present-with-`null` vs absent, kebab spelling, `project --json` `path` and every other key byte-identical to the v0.11.0 binary (`git show d689558:` into a scratch build), mutating-op JSON unchanged.
(e) Abort paths: a relative registry path with an unresolvable config dir, a missing path, `__threads__` removed, a corrupt QUESTIONS.md — `umbod project` and `umbod list` both exit 0 and neighbours' rows are unaffected.
(f) Human output with color forced (`CLICOLOR_FORCE=1` or the crate's own switch) and with `NO_COLOR`: column alignment with SGR on, the `(here)` suffix painted with the name, no raw escapes outside `ux::color`, no glyphs.
(g) Consolidation survived: one summary function feeding both commands, one QUESTIONS.md parse per topic, one `StatedId` painter, `render_field` delegating.
(h) Drift: `umbod status`, `umbod show` output byte-identical to v0.11.0; `regen_docs --check`; no version or CHANGELOG change.
Instruct: "Assume something is wrong and find it. An all-clear without having genuinely run each attack is a failed review."
**Deliverables**: none in-repo — a verifier report returned to the coordinator; accepted-risk notes appended to the campaign Gotchas
**Consistency Checks**: `! env -u LS_COLORS cargo test --no-fail-fast 2>&1 | grep -q "test result: FAILED"` (expected: PASS)
**Commit**: `docs(roadmap): record integrated verification outcome for state-colored names`
