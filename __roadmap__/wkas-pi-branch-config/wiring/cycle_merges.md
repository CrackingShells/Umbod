# Cycle-boundary merges

**Goal**: Thread the resolved working branch through the begin-cycle and finish-cycle merges.
**Pre-conditions**:
- [ ] `resolver` done — `working_branch` available
**Success Gates**:
- ⬜ `cargo build` green `[run]`
- ⬜ No hardcoded `"main"` branch literal remains in the two merge call sites: `! grep -n '"main"' src/commands/llm/begin_cycle.rs src/commands/llm/finish_cycle.rs` `[static]`
**References**: `src/commands/llm/begin_cycle.rs` §cycle-boundary sync (lines 177-219, `main → topic` merge source/template/advisories); `src/commands/llm/finish_cycle.rs` §`merge_back_to_main_or_refuse` (lines 449-489, `topic → main` merge target/template/advisories); `src/git_ops.rs` §`working_branch` and §`merge_no_ff` (resolver and merge helper — confirm it takes `&str` branch names)

## Step 1: resolve branch in begin-cycle merge
**Goal**: Make the begin-cycle `main → topic` sync use the configured working branch as source.
**Implementation Logic**:
In `src/commands/llm/begin_cycle.rs`, bind the resolved branch ONCE near the existing repo/signature setup: `let pi_branch = crate::git_ops::working_branch(&repo);`. Replace the hardcoded `"main"` merge source (line 180) with `&pi_branch` (deref-coerces to `&str`). Update the merge-commit message template (lines 184-186) and every `eprintln!` advisory that names `main` (lines 193-218) to interpolate `pi_branch`. These advisory/template strings are not `WkasError` strings, so keep the human phrasing — only substitute the branch. Reuse the single `pi_branch` binding everywhere to avoid divergent messages.
**Deliverables**: `src/commands/llm/begin_cycle.rs` (`pi_branch` binding via `working_branch`, merge source + template + advisories referencing `pi_branch`)
**Consistency Checks**: `cargo build && ! grep -n '"main"' src/commands/llm/begin_cycle.rs` (expected: PASS)
**Commit**: `feat(wkas-pi-branch-config): resolve branch in begin-cycle sync`

## Step 2: resolve branch in finish-cycle merge-back
**Goal**: Make the finish-cycle `topic → main` merge-back target the configured working branch.
**Implementation Logic**:
In `src/commands/llm/finish_cycle.rs`, `merge_back_to_main_or_refuse` hardcodes `"main"` as the merge target (line 460). Resolve the branch via `working_branch(repo)` (bind once at the call site that has `&repo` and pass it in, or resolve inside the helper from its `repo` parameter — keep a single binding), replace the `"main"` target with `&branch`, and update the merge-commit template (line 456) and stderr advisories to interpolate the branch. Confirm `merge_no_ff` accepts `&str` for branch names (it does — validates the `&branch` deref). Keep the human phrasing of advisory strings.
**Deliverables**: `src/commands/llm/finish_cycle.rs` (`merge_back_to_main_or_refuse` resolving the branch via `working_branch`, merge target + template + advisories referencing the resolved branch)
**Consistency Checks**: `cargo build && ! grep -n '"main"' src/commands/llm/finish_cycle.rs` (expected: PASS)
**Commit**: `feat(wkas-pi-branch-config): resolve branch in finish-cycle merge-back`
