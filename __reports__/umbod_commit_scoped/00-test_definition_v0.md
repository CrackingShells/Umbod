# umbod scoped-commit consolidation — Test Definition (v0)

Date: 2026-07-30

## Executive Summary

**What must be proven.** That a clean repository stays clean after every `umbod` command — index included — and that this property is enforced by assertions which demonstrably fail when the fix is absent.

The campaign consolidates a three-times-duplicated "scratch-index commit" pattern into one `git_ops::commit_scoped` and migrates four call sites onto it. The bug being fixed (`umbod ack` leaving the on-disk git index holding pre-commit blobs) shipped and survived undetected in a suite of **923 passing tests**, because the suite asserts *that a commit landed* — HEAD moved, message shape, tree contents — and never *that the repository is clean afterwards*. Exactly **2 of 923** tests assert cleanliness, both in one file.

That is the coverage thesis of this report: the missing assertion is not one more test, it is a *class* of assertion absent from the suite.

**Top risks and how tests address them.**

| ID | Risk | Addressed by |
|:---|:-----|:-------------|
| R1 | Stale on-disk index after a scratch-index commit — the shipped bug | Cleanliness assertion on every migrated command + e2e scenario 05 |
| R2 | The shared helper fixes one call site while regressing another | Each of the 4 call sites keeps its own cleanliness assertion; existing tree-content assertions retained unchanged |
| R3 | `begin-cycle` sweep-stop is an intentional behaviour change no existing test can assert | One new test + e2e scenario 04, both authored red |
| R4 | The refactor changes *what* is committed, not just how (wrong path list, parent, or author) | Existing tree-content and identity assertions kept as the invariant half of the contract |
| R5 | A `tests/common/` fixture merge silently defangs an existing assertion | Byte-diff before every move; divergence captured as a parameter; before/after pass-set comparison |
| R6 | The cleanliness assertion itself gives a false pass | A self-test proving it panics on a synthetically stale index and not on a clean repo |

**Estimated volume and tiers.** 15 scenarios: **13 strengthened existing tests** (one assertion added each, zero new `#[test]` functions), **2 new regression tests** for the behaviour change, plus 5 e2e scenarios and 1 helper self-test. Within the method's heuristics — bug fix 2–3, refactor 1–2 per changed unit across 7 changed units.

## Scope

### In scope
- On-disk index consistency after every command that creates a commit on `HEAD`
- Scope discipline: unrelated pre-staged content must never enter a protocol commit
- The CLI process boundary — the compiled binary driven across multi-command sessions
- Fixture consolidation, only where provably behaviour-preserving

### Out of scope
- `write_pi_snapshot` and `store_cycle_hash` — parentless tree-only commits on hidden refs; never move `HEAD`, never touch the index
- `merge_no_ff`'s own index handling — reconciled by its following `checkout_head`, since `git2`'s `CheckoutBuilder::update_index` defaults to true (verified in `git2-0.18.3/src/build.rs:421-424`)
- Migrating `finish_cycle::commit_close_cycle` — deferred by PI decision; its leak is unreachable behind the L3 gate. Covered here only by a comment recording the safety property
- `checkout_branch`'s refusal diagnostic — raised as a separate proposal; the gate is correct and must not be weakened
- The genuinely divergent fixture families — deferred, each with a recorded reason

### Assumptions
- Baseline is `cargo test` = 923 passed / 0 failed across 53 binaries; any drop is a regression
- `git` CLI is on `PATH` (several fixtures already skip themselves when absent)
- `ack.rs` is at pristine `HEAD`; the earlier candidate fix was discarded

### Trust boundaries
- **Exercised for real, never mocked:** libgit2 (`git2` crate), the real `git` CLI for cross-checks, the real filesystem, and — new in this campaign — the real compiled `umbod` binary as a subprocess
- **Isolated:** every test and scenario runs in a `mktemp -d` sandbox with `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM` neutralised, so the developer's global git config cannot influence a result
- **Not involved:** no network, and no `dirtree-rdm` dependency in the e2e harness (roadmap-ref paths are pre-created as plain files)

## Test Matrix

| Group | Scenario | Risk it covers | Tier | Setup / Data | Assertion (observable) |
|------:|----------|----------------|------|--------------|-------------------------|
| Primitive | `commit_scoped` leaves the index consistent with the new HEAD | R1 | regression | NEW — inline `#[cfg(test)]` in `git_ops.rs`; temp repo, modify a tracked file | `repo.statuses()` (tracked) is empty after the call |
| Primitive | `commit_scoped` excludes unrelated staged content and leaves it staged | R2, R3 | regression | NEW — inline; stage an unrelated path first | Path absent from commit tree; its index entry present with unchanged blob |
| Primitive | empty `paths` creates no commit | R2 | regression | NEW — inline | Returns `None`; `HEAD` unmoved |
| Primitive | missing path errors rather than panicking | R2 | regression | NEW — inline | `Err` returned; no panic |
| Primitive | empty repo yields a parentless commit | R4 | regression | NEW — inline; repo with no `HEAD` | Commit has 0 parents; tree is exactly the overlaid paths |
| ack | `ack` leaves the tracked tree clean after committing PI edits | R1 | regression | STRENGTHEN `cmd_ack.rs:280` `cmd_ack_commits_pi_edits_when_changed` (asserts HEAD advanced, `pi-ack(alpha):` prefix, 4 PI paths in tree) → add `assert_repo_clean_tracked` | `git status` (tracked) empty; PI files' index blob equals the new HEAD blob |
| ack | repeated `ack` stays clean on *every* run | R1 | regression | STRENGTHEN `cmd_ack.rs:401` `cmd_ack_multiple_runs_idempotent` (asserts HEAD unchanged over 3 runs) → assert cleanliness after each run | Catches a fix that only refreshes on the final call |
| ack | `ack` still ignores unrelated staged changes | R2 | regression | KEEP `cmd_ack.rs:350` unchanged — the scope-discipline guard | Unrelated `draft.md` absent from tree, still staged |
| init | `init` leaves no stray files at all | R1 | regression | STRENGTHEN `cmd_init.rs:86` happy path (asserts templates, STATUS defaults, tree, hook, gitignore sentinel) → add `assert_repo_clean_untracked` | Nothing reported by `git status`, untracked included |
| inbox-ack | `inbox-ack` leaves the tracked tree clean; cycle-subdir archive path handled | R1, R4 | regression | STRENGTHEN `cmd_inbox_ack.rs:342` (asserts one commit, prefix, tree paths, cleared INBOX, archive content) → add `assert_repo_clean_tracked` | `git status` (tracked) empty; archive under `cycles/cycle-NNN/` committed correctly |
| begin-cycle | `begin-cycle` excludes an unrelated pre-staged file | R3 | regression | NEW `begin_cycle_ignores_unrelated_staged_changes`, shaped on `cmd_ack.rs:350`; HEAD on `topic/<slug>` (the reachable path) | `draft.md` absent from commit tree AND still staged with unchanged blob |
| begin-cycle | the pi-reviewed flip still lands clean | R1, R2 | regression | KEEP `cmd_begin_cycle.rs:841` unchanged — already the canonical pattern | (existing) `repo.statuses()` tracked-only empty |
| non-migrated | single-path live-index commands stay clean | R2 | regression | STRENGTHEN `cmd_priority.rs:98` and `cmd_state_transitions.rs:283` → add `assert_repo_clean_untracked` | Pins already-correct behaviour so a later refactor cannot regress it silently |
| merge-back | all four finish-cycle outcomes leave `main` clean | R1, R4 | regression | STRENGTHEN `cmd_finish_cycle.rs:816/847/874/897` (assert `main` advanced, 2-parent merge) → add `assert_repo_clean_untracked` | Catches a fix working for `Open` but not `Escalated`/`Blocked`/`ProposedResolution` |
| broad guard | a full 6-command session ends clean | R1, R2, R4 | regression, integration (`component`) | STRENGTHEN `commit_format.rs:180` — already drives `init→pause→resume→priority→begin-cycle→finish-cycle` in ONE repo | One assertion covering every commit-producing command; cheapest broad guard in the suite |
| gate causality | the repo is clean *before* the next gated command | R1 | regression, integration (`component`) | STRENGTHEN `cmd_pi_branch_alignment.rs:422` (asserts the next command returns `Ok`) → assert cleanliness before it | Separates "genuinely clean" from "the gate happened not to trip" — the conflation that hid this bug |
| e2e | PI lifecycle via the real binary stays clean throughout | R1 | integration (`end_to_end`) | NEW `tests/e2e/01_pi_lifecycle.sh` — init→ask→inbox→ack→priority→pause→resume→close→reopen | `git status --porcelain` empty and the three-hash triple equal after EVERY command |
| e2e | a full PI+worker cycle stays clean | R1 | integration (`end_to_end`) | NEW `02_full_cycle.sh` — ack→begin-cycle→inbox-ack→finish-cycle→ack | As above, per command |
| e2e | three consecutive cycles are never blocked by phantom dirt | R1 | integration (`end_to_end`) | NEW `03_multi_cycle.sh` | No command refuses; repo clean at every boundary |
| e2e | pre-staged content survives, uncommitted | R3 | integration (`end_to_end`) | NEW `04_scope_discipline.sh` — authored RED | Unrelated file absent from every protocol commit tree, still staged |
| e2e | the PI's reported symptom, executable | R1 | integration (`end_to_end`) | NEW `05_phantom_dirty_gate.sh` — authored RED | After `ack`: clean AND the next `begin-cycle` is not refused |
| meta | the cleanliness assertion can actually fail | R6 | regression | NEW self-test; hand-corrupt an index to synthesise phantom-`MM` without any `umbod` command | Helper panics on the stale index; does NOT panic on a clean repo |
| meta | fixture consolidation changes no test's semantics | R5 | development (throwaway) | Byte-`diff` each duplicate against the shared version before deleting any copy; compare full pass SET to baseline | Identical fixture output; pass set unchanged apart from strengthened tests |

## Fixtures / Test Data Strategy

No `tests/test_data/` directory is needed — every fixture is constructed programmatically, which is right for git-state testing where the *repository shape* is the fixture.

- **Shared Rust fixtures** move to `tests/common/` (`mod.rs` + `repo.rs`, `topic.rs`, `branch.rs`, `cleanliness.rs`). Mechanism: cargo's `tests/common/mod.rs` convention, not `#[path]`. `#![allow(dead_code)]` is required because the module compiles independently into each test binary.
- **Only byte-identical families move now** — verified by `diff`, not assumed: `init_repo_with_main_commit` (16 copies), `default_status` (9), `git_cli_available` (6), `umbod_bin` (3), `force_state` (3), `head_commit_message` (2), `arrange_topic` (2).
- **One family reconciled by parameter:** `write_gitignore(root, extra_lines)`, because `cmd_next_begin_flow.rs:68` legitimately writes a shorter ignore list than its two siblings.
- **Four families deliberately NOT merged**, each with a doc comment recording why: `scaffold_topic_*`, `checkout_topic_branch`, `make_topic`, `commit_workdir`. Two are name collisions rather than duplicates; one exists specifically to vary git identity.
- **The tracked/untracked split is a fixture consequence, not a style choice.** `reset_stall_counter` writes an untracked `.umbod/`, and only fixtures that run production `run_init` inherit the ignore rule. Fixtures lacking it must use the tracked-only assertion.
- **e2e sandboxes** are `mktemp -d` + `git init` with pinned identity, `trap cleanup EXIT`, and neutralised global/system git config.

## Observability Requirements

- The cleanliness assertion must print, per offending path: porcelain-style flags plus the **HEAD / index / worktree blob triple** and its three pairwise equality results. This is the decomposition that distinguishes a phantom-stale index (`HEAD == worktree`, index differs) from a genuine unresolved edit (all three differ). A bare `assert!(statuses.is_empty())` is not acceptable — it reports a count and explains nothing.
- Each e2e scenario prints its sandbox path on failure and exits non-zero at the first failed assertion, so a failure is reproducible by hand.
- The falsifiability proof captures, per revert, the command run and the diagnostic printed, into `01-findings_v0.md`. Claims of verification without captured output are not evidence.

## Minimal Must-Run Regression Set

Run in this order — the helper self-test first, because everything below depends on that assertion being non-vacuous.

1. Cleanliness-helper self-test
2. `git_ops` inline: index-consistency and scope-discipline
3. `cmd_ack_commits_pi_edits_when_changed`, `cmd_ack_multiple_runs_idempotent`, `cmd_ack_ignores_unrelated_staged_changes`
4. `cmd_inbox_ack_commits_inbox_clear_and_archive`, `cmd_init_happy_path_writes_templates_and_commits_on_main`
5. `begin_cycle_commits_pi_reviewed_flip`, `begin_cycle_ignores_unrelated_staged_changes`
6. `finish_cycle_merges_open_outcome_to_main` (the `Open` variant represents the four)
7. `commit_format.rs::umbod_authored_commits_conform_to_conventional_commits_regex`
8. `tests/e2e/04_scope_discipline.sh`, `tests/e2e/05_phantom_dirty_gate.sh`

## Scope Control Notes

**Consolidations made.**
- 13 of 15 matrix rows are single assertions added to tests that already exist and already pass — no new `#[test]` functions, per the explicit instruction to repurpose rather than grow.
- The four finish-cycle outcome siblings take the *same* one-line addition rather than four bespoke tests.
- The sweep-stop assertion pair (`absent from tree` + `still staged, blob unchanged`) is factored into `tests/common/` so the `ack` and `begin-cycle` copies cannot drift.
- One representative outcome (`Open`) stands for the four in the must-run set; the other three remain in the full suite.
- `commit_format.rs:180` is used as a single broad guard instead of adding per-command end-to-end tests.

**Justification for the e2e additions.** Five new scenarios exceed what a bug fix would normally warrant. The justification is structural, not defensive: all 923 existing tests call library functions in-process, so none can observe index persistence across process boundaries — a library test may hold a `Repository` with a warm in-process index cache where a fresh `umbod` process cannot. This is the layer where the defect actually manifested for the PI, and it had no coverage at all.

**Known coverage gap, accepted.** `finish_cycle::commit_close_cycle` keeps its live-index shape. Its safety rests on the L3 gate refusing beforehand — verified empirically, but that dependency is documented in a comment rather than pinned by a test. Recommended follow-up (filed as a notice, not done here): a test asserting the L3 gate blocks staged content before `commit_close_cycle` runs, making the property enforced rather than incidental.
