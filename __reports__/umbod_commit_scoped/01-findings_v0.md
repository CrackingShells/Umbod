# Falsifiability proof — Findings (v0)

Date: 2026-07-30

## Executive summary

The campaign's new coverage was tested by breaking each fix and observing the failures. **Every row of the matrix produced a red, and one produced far more red than predicted.** Full suite restored to 949 passed / 0 failed / 0 ignored afterwards, all five e2e scenarios green.

This report exists because the defect it fixes survived ~940 passing tests. A regression test nobody has watched fail is not evidence, so the reverts below were executed rather than asserted.

## Headline result: consolidation made the blast radius visible

Removing a **single block** — `commit_scoped`'s post-commit on-disk index refresh, five lines — turns **19 distinct tests red across 11 test binaries**:

| Command | Tests that went red |
|:---|:---|
| `ack` | `cmd_ack_commits_pi_edits_when_changed`, `ack_then_priority_preserves_acked_content`, `ack_leaves_repo_clean_after_each_of_several_commits` |
| `init` | `cmd_init_happy_path_writes_templates_and_commits_on_main`, `cmd_init_gitignore_idempotent`, `cmd_init_is_idempotent_for_hook_across_topics` |
| `inbox-ack` | `cmd_inbox_ack_commits_inbox_clear_and_archive` |
| `begin-cycle` | `begin_cycle_commits_pi_reviewed_flip`, `begin_cycle_writes_writable_tracked_worklog_template` |
| `priority` / `state_change` | `cmd_priority_normal_to_high_writes_status_and_commits`, `cmd_state_transitions_commit_lands_on_main_branch` |
| `finish-cycle` | `finish_cycle_blocked_on_questions_marks_leaf_blocked`, `finish_cycle_open_outcome_leaves_roadmap_unchanged`, `finish_cycle_proposed_resolution_marks_leaf_done` |
| identity / flow / format | `agent_commands_use_umbod_agent_config`, `cmd_next_begin_flow_happy_path`, `umbod_authored_commits_conform_to_conventional_commits_regex`, `gated_command_succeeds_immediately_after_finish_cycle` |
| primitive | `git_ops::tests::commit_scoped_leaves_index_consistent_with_head` |

Plus e2e scenarios **01** and **05**.

Two things this demonstrates that a count alone would not:

1. **The defect cascades.** Several of these are not cleanliness assertions at all — `cmd_init_gitignore_idempotent`, `cmd_init_is_idempotent_for_hook_across_topics`, `cmd_next_begin_flow_happy_path`, `agent_commands_use_umbod_agent_config` fail because a stale index breaks the *next* operation. The original bug report framed the impact as a blocked gate; the real blast radius is wider.
2. **Consolidation is load-bearing, not cosmetic.** One primitive means one place to get right and one place whose breakage is immediately visible. Before this campaign the same logic existed in three hand-rolled copies, and breaking one of them would have lit up only that command's tests — which is exactly how `ack`'s copy drifted unnoticed.

Prediction was "six things across four commands". Actual was 19 across 8 command areas. The prediction was wrong in the reassuring direction.

## Matrix

| # | Revert | Predicted red | Observed | Verdict |
|:--|:---|:---|:---|:---|
| 1 | `commit_scoped`'s post-commit index refresh removed | 6 tests, 4 commands | 19 tests, 11 binaries, + e2e 01 and 05 | **PASS** (exceeded) |
| 2 | `commit_scoped`'s scratch index seeded from `repo.index()` instead of `HEAD`'s tree | scope-discipline guards | `commit_scoped_does_not_leak_unrelated_staged_content`, `cmd_ack_ignores_unrelated_staged_changes`, `begin_cycle_ignores_unrelated_staged_changes`, e2e 04 | **PASS** |
| 3 | `begin_cycle::commit_paths` restored to the live-index shape | `begin_cycle_ignores_unrelated_staged_changes`, e2e 04 | both red | **PASS** — executed by the implementing agent; the coordinator verified the equivalent property via revert 2, which breaks the same guard through the primitive |
| 4 | each cleanliness-helper branch neutered in turn | one self-test each | exactly one red per branch, others green | **PASS** |
| 5 | tracked file dirtied before three sweep assertions | those assertions | red with correct "genuine unstaged edit" diagnosis | **PASS** |

Sample diagnostic, revert 1 (the shape that names the bug):

```
index    = fad7efd996b9359e095ba1f63ebd67f46749fd2f
HEAD     = e54c93e697bf168112225bfd1372dd8b4ef9faee
worktree = e54c93e697bf168112225bfd1372dd8b4ef9faee
index == HEAD? NO   HEAD == worktree? yes
DIAGNOSIS: phantom-stale index — HEAD == worktree, but the on-disk index
still holds a DIFFERENT (pre-commit) blob.
```

## Correction to the original audit

The audit concluded `merge_no_ff` was unaffected **because** its following `checkout_head` reconciles the index (`git2`'s `CheckoutBuilder::update_index` defaults to true). The conclusion holds; the stated mechanism does not.

Setting `update_index(false)` on **both** the merge checkout (`git_ops.rs:1106`, `:1190`) and the realignment checkout (`git_ops.rs:228`) leaves every `cmd_finish_cycle` and `cmd_pi_branch_alignment` test green. Two reasons:

- In finish-cycle's flow HEAD is on `topic/<slug>` merging *into* the PI branch, so `merge_no_ff`'s `checkout_head` is **skipped entirely** — it only runs when HEAD is already on the target.
- By the time the HEAD realignment checkout runs, the topic and PI-branch trees are already identical, so the reconciliation is a **no-op**.

So the merge path is safe because nothing needs reconciling there, not because a library default reconciles it. Practical consequence: the seven sweep assertions are dirty-worktree guards; they are **not** evidence about the merge path's index handling. Recorded so nobody later mistakes them for that.

## Recorded limitations

- The seven un-migrated sites do not route through `commit_scoped`, so they cannot produce the phantom-stale-index shape. Their break demonstrations surface as "genuine unstaged edit". They prove reachability, not coverage of that specific shape.
- `cmd_ack_multiple_runs_idempotent` takes the `NoChanges` path on all three runs, so its cleanliness assertions cannot catch a partial-refresh bug. Its comment now says so. The property is covered by `ack_leaves_repo_clean_after_each_of_several_commits`, which was proven red both under a full revert and under a simulated partial fix gated to refresh only on the final call.
- `finish_cycle::commit_close_cycle` keeps the live-index shape by decision; its safety rests on the L3 gate and is documented in a comment, not pinned by a test. Follow-up recommended in `01-notice_finish_cycle_scope_v0.md`.

## Final state

- `cargo test` — 949 passed, 0 failed, 0 ignored
- `cargo clippy --all-targets` — clean
- e2e — 01: 24 passed, 02: 23 passed, 03: 43 passed, 04: 7 passed, 05: 7 passed
- `grep -c "IndexEntry {" src/` — 1 (only `git_ops.rs`; was 3)
- Working tree clean of all reverts, verified by `git status --porcelain` and a marker grep
