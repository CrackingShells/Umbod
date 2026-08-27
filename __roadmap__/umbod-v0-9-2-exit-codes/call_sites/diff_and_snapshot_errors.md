# Diff And Snapshot Errors

**Goal**: Type `llm/diff.rs`'s lookup failures and give `git_ops`' snapshot-ref misses a recoverable not-found signal.
**Pre-conditions**:
- [ ] All four level-0 leaves merged, including `git_ops_shared_helpers`
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_wake_diff --test git_snapshots` passes with exit-code assertions
- ⬜ Zero `fn find_topic` definitions remain in `diff.rs`
- ⬜ A missing snapshot ref surfaces as `E_NOTFOUND` (4) through `umbod diff`, not `E_INTERNAL`
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — `diff.rs` sites and the `git_ops.rs:528` raw-`?` finding a plain grep would miss

## Step 1: Assert the documented exit codes
**Goal**: Pin the three user-facing diff failures as exit-code assertions.
**Implementation Logic**:
Conditions: unknown topic slug via the private `find_topic` (NotFound/4, near line 229); no prior
cycle to default `--from` against (NotFound/4, near line 171); a `--from`/`--to` range naming a
snapshot ref that does not exist (NotFound/4, surfacing from `git_ops.rs` near line 528).
The no-prior-cycle case is settled as `NotFound`, not `Refused`: `docs/cli.md` documents diff as
"4 (E_NOTFOUND): topic not found, or cycle range names a snapshot that does not exist". Do not
re-litigate.
The snapshot-ref case needs a fixture with a cycle whose snapshot ref was never written or was
pruned. `tests/git_snapshots.rs` already builds snapshot fixtures — reuse its helpers rather than
hand-rolling a repo.
**Deliverables**: `tests/cmd_wake_diff.rs` — `#[test]` cases for unknown topic, no prior cycle, and missing snapshot ref, each using a `common::expect_*` helper
**Consistency Checks**: `cargo test --test cmd_wake_diff` (expected: FAIL)
**Commit**: `test(llm): assert E_NOTFOUND on diff topic, cycle and snapshot-ref misses`

## Step 2: Type `diff.rs`'s own sites
**Goal**: Convert the topic lookup, the enumerate call and the no-prior-cycle case.
**Implementation Logic**:
Delete the private `fn find_topic` (near line 229) and call `crate::commands::shared::find_topic`.
Convert the `enumerate_topics` site (near line 150) to `.map_err(UmbodError::from)?` — explicitly, not
via a bare `?`.
Convert the no-prior-cycle site (near line 171) to `UmbodError::NotFound`, keeping the "pass --from N
explicitly" remediation text.
**Deliverables**: `src/commands/llm/diff.rs` — private `find_topic` removed, `shared::find_topic` adopted, `enumerate_topics` and no-prior-cycle sites converted
**Consistency Checks**: `cargo test --test cmd_wake_diff` (expected: FAIL)
**Commit**: `fix(llm): map diff topic and cycle-range misses to E_NOTFOUND`

## Step 3: Make a missing snapshot ref recoverable
**Goal**: Let a caller distinguish "this ref does not exist" from any other libgit2 failure.
**Implementation Logic**:
`git_ops.rs` near line 528 does `let r = repo.find_reference(&ref_name)?;` — a raw `?` folding into
`GitOpsError::Git(#[from] git2::Error)`, a catch-all with no dedicated not-found variant. A second
occurrence sits near line 670. Both then bubble through `diff.rs` (near line 178) into a generic
`anyhow` chain and exit 15.
Do NOT add a blanket `From<GitOpsError> for UmbodError`. `GitOpsError::Invalid(String)` collapses at
least three distinct causes into free-form text and cannot be mapped by variant without matching on
message strings, which is worse than the status quo. That re-modelling is out of scope.
Instead, make the not-found case distinguishable at the source: inspect the `git2::Error` and, when it
is a missing reference, return a dedicated signal the caller can match on — either a new
`GitOpsError::RefNotFound { ref_name }` variant, or a typed error local to this path. Judge whether
`git2::Error::code() == ErrorCode::NotFound` is trustworthy enough to promote here; if you conclude it
is not, report that as a finding rather than guessing.
Then map that signal to `UmbodError::NotFound` at the `diff.rs` call site, keeping the mapping local
per this crate's convention.
Adding a variant to `GitOpsError` may force new match arms elsewhere. Check every `GitOpsError`
consumer compiles and that no existing behaviour shifts.
**Deliverables**: `src/git_ops.rs` — a distinguishable missing-reference signal at both the ~528 and ~670 sites; `src/commands/llm/diff.rs` — local mapping of that signal to `UmbodError::NotFound`
**Consistency Checks**: `cargo test --test cmd_wake_diff --test git_snapshots` (expected: PASS)
**Commit**: `fix(git-ops): surface a missing snapshot ref as E_NOTFOUND instead of E_INTERNAL`

## Step 4: Confirm no regression across git-touching suites
**Goal**: Prove the `GitOpsError` change did not disturb unrelated git paths.
**Implementation Logic**:
The `git_ops.rs` edit is the riskiest change in this leaf because many suites exercise it indirectly.
Run the full suite, and confirm `git_branches`, `git_snapshots`, `git_tags`, `git_ops_merge_no_ff`,
`cycle_immutability` and `precommit_e2e` all pass. Then sweep both files for surviving `anyhow!` sites
and justify each.
**Deliverables**: none (verification only); Progress note listing surviving sites and confirming the git-suite results
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(git-ops): verify snapshot-ref typing leaves git suites green`
