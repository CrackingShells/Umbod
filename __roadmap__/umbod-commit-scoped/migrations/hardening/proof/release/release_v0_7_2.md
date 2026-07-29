# Cut v0.7.2

**Goal**: Release v0.7.2 per `docs/release.md`, and file the two items this campaign deliberately deferred rather than folding in.
**Pre-conditions**:
- [ ] Falsifiability proof recorded in `__reports__/umbod_commit_scoped/01-findings_v0.md`
- [ ] `cargo test` ≥923 passed / 0 failed; working tree clean; all leaves merged to `main`
**Success Gates**:
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` prints `v0.7.2`
- ⬜ `CHANGELOG.md` regenerated with a `## [0.7.2]` section listing the ack fix under Bug Fixes
- ⬜ Annotated tag `v0.7.2` on `main`, targeting the bump commit, which sits ON TOP of the leaf merge commits
- ⬜ `cargo build` clean at the new version; `umbod doctor` reports fresh after reinstall from the canonical checkout
- ⬜ Both deferred items filed as reports under `__reports__/umbod_commit_scoped/`
**References**: [R01 Test Definition](../../../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — scope of what shipped versus what was deferred

## Step 1: Integrate, bump, tag
**Goal**: A clean, linear, stakeholder-readable history with the release metadata in the canonical place.
**Implementation Logic**:
Integration is the coordinator's alone. Each verified leaf branch is rebased onto the current tip of the integration branch so its commits replay linearly, then landed with `git merge --no-ff` so every leaf stays one explicit, labelled, reviewable merge commit. Never a root-merge — that produces the criss-cross history this repo's git-discipline reference forbids. Any rebase or conflict resolution invalidates prior verification: re-run the suite before the merge is accepted.

The version bump lands on `main` ON TOP of the merges, never inside a feature branch — this is settled repo practice (see `4bf1213 chore(umbod-semver): bump to v0.7.1`, which sits above `e97990e merge(umbod-head-realign)`). Compute the version rather than assuming it: `git cliff --bumped-version --include-path "skills/umbod/**"`. It should be `v0.7.2` because this campaign contains `fix` and `refactor` commits only, and per `docs/semver-policy.md` both bump patch while `test` and `report` are skipped. If it prints anything else, stop and reconcile — a stray `feat` would mean a leaf's commit type misrepresents its change.

Then reinstall from the CANONICAL checkout, not this worktree: the binary embeds the path of the tree it was built from for `umbod doctor`'s staleness check, so installing from a temporary worktree leaves `doctor` reporting STALE once that worktree is removed.

Finally, file the two deferred items so they are not lost as session-local knowledge. Neither is a code change here — both were consciously kept out of a patch release.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` (version `0.7.2`), `skills/umbod/scripts/umbod/CHANGELOG.md` (regenerated), annotated tag `v0.7.2`; `__reports__/umbod_commit_scoped/01-notice_finish_cycle_scope_v0.md` — proposes migrating `finish_cycle::commit_close_cycle` onto `commit_scoped`, records that its leak is currently unreachable behind the L3 gate, flags the `stage_roadmap_ref_mutations` missing-file-tolerance hazard, and recommends a gate-pinning test as the cheaper first step; `__reports__/umbod_commit_scoped/01-notice_checkout_gate_diagnostic_v0.md` — proposes teaching `git_ops::checkout_branch`'s refusal to distinguish an index-only disagreement from a genuinely modified working tree, with the note that the gate itself is correct and must not be weakened.
**Consistency Checks**: `git cliff --bumped-version --include-path "skills/umbod/**"` (expected: `v0.7.2`) and `cargo build` (expected: PASS)
**Commit**: `chore(umbod-semver): bump to v0.7.2`
