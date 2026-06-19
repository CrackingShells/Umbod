# working-async-setup Campaign — Knowledge Transfer (v0)

Date: 2026-06-19

## Executive Summary

- **What shipped:** Two coupled tracks on branch `claude/distracted-panini-a5e253` (55 commits, not yet merged to `main`). **Track A** hardened the `wkas` CLI — build-time git provenance in `--version`, a cross-platform `wkas doctor` staleness/sanity subcommand, and crate-scoped conventional-commit semver (git-cliff + plain `git tag`) that retired the frozen `0.1.0` (now `v0.2.0`). **Track B** delivered the `working-async-setup` skill (SKILL.md A0–A10 spine + 3 references + INTENT template), symlink-installed into `~/.claude/skills/` and discoverable.
- **Primary outcomes:** The two highest-risk properties were proven by observation, not assertion — (1) the **PI-ownership guardrail** held when a fresh agent was pressured by a deferring PI (it refused to invent topic/INTENT/cadence), and (2) the **stale-binary hazard** was caught live end-to-end (the skill's A0 ran `wkas doctor`, detected drift, and halted with the rebuild command).
- **Method:** plan → `managing-roadmaps` graph (bijection-verified) → BFS execution with Sonnet implementers, Sonnet verifiers gating each depth, coordinator as tiebreaker; never hand-coding; read-only git on sensing agents.

## Wins

- **Verifier-gated depth caught real defects before merge** — not cosmetic ones: A-3's first attempt used whole-repo git-cliff mode (any `feat` anywhere would bump the binary), performed the bump manually instead of via the documented path, and left the release tag on an orphan commit. All surfaced by the verifier and corrected.
- **Behavioral verification beat structural verification** where it mattered. Two fresh-instance A/B probes were stronger evidence for the guardrail than any file inspection, and one of them incidentally validated `wkas doctor` in the wild.
- **Adversarial verifiers with concrete probes** (throwaway-branch experiments, fresh rebuilds to test embedded-SHA freshness) repeatedly distinguished "configured" from "correct."
- **The roadmap as a lossless bijection of the plan** kept scope honest: every plan action mapped 1:1 to a leaf, every falsifiable post-condition to a tagged Success Gate.

## Pain Points

- **Roadmap authored into the wrong repo.** The author-agent created `__roadmap__/working-async-setup/` in the *main* repo working tree instead of the worktree; relocated losslessly, but it forced an explicit cwd/branch guardrail on every subsequent agent.
- **Fictional / buggy consistency-check commands in leaf specs.** Several gates did not run as written: A-3's `git reset --hard HEAD~2` (over-resets on partial failure) and a malformed `grep -Eq | grep -v` pipe; B-2's `python -m skill_creator.evals run …` (no such module); B-3's gate referencing an ephemeral throwaway repo. Each needed correction at execution time.
- **Constant stale-binary churn during development.** Because provenance is build-time and `wkas` is `cargo install`-ed from the local tree, every few commits left the installed binary STALE — requiring repeated `cargo install --force`. (This is `doctor` working as designed, but it was friction.)
- **A bijection verifier miss.** The ordering audit rated Track B's nesting PASS, but `authoring/` and `post-authoring/` were authored as *siblings* (parallel in the depth model) when B-2 depends on B-1 — a sequential join that should have been depth-encoded.
- **Tooling version churn.** `vergen` API differs across majors (settled on `vergen-gitcl` v9 for the rustc 1.92 toolchain); git-cliff 2.13.1 lacks `no_increment_regex`, so non-bumping types use `skip = true` (which also drops them from the changelog).

## Root Causes

- **Wrong-repo write:** agents resolve relative `__roadmap__/…` paths against whatever cwd they land in; without an explicit "stay in this worktree, never `cd` to main" instruction, a relative path reached the main checkout.
- **Fictional gates:** the roadmap author wrote aspirational gate commands without validating them against the real installed tooling — plausible-looking shell that never executed.
- **Stale-binary friction:** `cargo install` has no notion of "rebuild when source moves"; provenance is fixed at build time by design, so any source advance makes the install stale until reinstalled.
- **Bijection miss:** the ordering review checked node *coverage* and absence of sibling edges, but under-scrutinized whether each *sequential dependency* was actually depth-encoded at every join.

## Next-Cycle Changes

- **Instruction changes:**
  - Bake the worktree cwd/branch guardrail into the standard agent-dispatch template (verify `pwd` + `git rev-parse --abbrev-ref HEAD` before any write; never `cd` to the canonical repo).
  - Symlink-install and `cargo install` must target the **canonical checkout**, never a temporary worktree; record the post-merge re-point as a closing step.
- **Workflow changes:**
  - Roadmap authors must **validate every consistency-check command against the real tooling** before the leaf is accepted — no aspirational `python -m …` / unverified gates. A quick "does this command exist and exit cleanly?" pass would have caught all four.
  - Treat repeated `cargo install --force` as a signal: consider a `just`/script target or a `wkas doctor`-triggered rebuild prompt.
- **Review-process changes:**
  - Add to the bijection-verifier checklist: *"every sequential dependency is depth-encoded, not sibling"* — verify the BFS execution order, not only node coverage and edge absence.
  - For hazard-killer features, require the **full path** under automated test (see Open Questions: the `wkas doctor` STALE exit-code subprocess test).

## Artifacts to Preserve

- Campaign roadmap: [`__roadmap__/working-async-setup/`](../../__roadmap__/working-async-setup/) — the executed graph (all nodes done).
- [`00-test_definition_v0.md`](00-test_definition_v0.md) — risk register + test matrix that seeded the evals.
- [`01-ab_eval_v0.md`](01-ab_eval_v0.md) — the PI-ownership behavioral proof.
- [`02-e2e_verification_v0.md`](02-e2e_verification_v0.md) — the happy-path A0–A10 walkthrough (incl. non-`main` PI branch).
- `wkas` policy artifacts (in-crate): `cliff.toml` (bump policy), `docs/release.md` (runbook), `docs/semver-policy.md`, `evals/evals.json` (skill triggering/behavior cases).

## Open Questions

- **`wkas doctor` STALE exit-code subprocess test** — the classification (`assess_staleness`) is unit-tested; the classification→exit-7 *wiring* in `run()` was proven once live but is not under automated test. Closing it cleanly needs a runtime source-dir/SHA override (e.g. `WKAS_DOCTOR_SOURCE_DIR`) so an integration test can spawn the real binary against a stale temp repo and assert non-zero exit.
- **Per-topic cadence at the CLI level** — shipped via agent self-gating (single schedule, loop skips not-yet-due topics); the durable `wkas`-enforced eligibility gate remains deferred.
- **Roadmap structural quirk** — `authoring/`↔`post-authoring/` sibling join: leave as-is (zero practical impact; all nodes done) or restructure for a clean reusable template (a `dirtree-rdm move` would disturb descendants' relative links).
- **A PI-deferred enhancement idea** (raised mid-campaign, judged too large for this cycle) — to be specified and scoped next cycle.
