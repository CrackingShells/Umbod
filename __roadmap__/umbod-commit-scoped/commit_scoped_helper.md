# Scoped-commit primitive in git_ops

**Goal**: Add one `git_ops::commit_scoped` that builds a commit tree from a `HEAD`-seeded scratch index, commits to `HEAD`, and refreshes the on-disk index for exactly the paths it staged — the step whose omission in `ack` is the reported bug.
**Pre-conditions**:
- [x] Baseline `cargo test` = 923 passed / 0 failed
- [x] `ack.rs` at pristine `HEAD` (candidate fix discarded)
**Success Gates**:
- ⬜ `cargo build && cargo clippy --all-targets` clean, no new warnings
- ⬜ `cargo test` ≥923 passed / 0 failed
- ⬜ Inline test proves `repo.statuses()` is empty after a `commit_scoped` that modifies a tracked file
- ⬜ Inline test proves an unrelated staged path is neither in the commit tree nor disturbed in the index
- ⬜ With the post-commit refresh block commented out, the index-consistency test FAILS — observed and recorded
**References**: [R01 Test Definition](../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risks R1 (stale index) and R2 (shared helper regresses one call site)

## Step 1: Add `commit_scoped` with both guarantees and inline coverage
**Goal**: One canonical implementation of the scratch-index commit, carrying scope discipline and index consistency as documented, tested guarantees.
**Implementation Logic**:
`src/git_ops.rs` is the protocol-specific git layer but has no commit-tree building today, so its module doc gains one paragraph in the existing enumerated-list voice naming this single new capability. It must not be retconned as "the commit layer" generally — the parentless snapshot commit (`write_pi_snapshot`) and the merge commit (`merge_no_ff`) deliberately stay outside it.

Signature: `pub fn commit_scoped(repo: &Repository, paths: &[PathBuf], sig: &git2::Signature<'_>, commit_type: CommitType, scope: &str, summary: &str) -> GitOpsResult<Option<Oid>>`. Empty `paths` returns `Ok(None)` — no commit, `HEAD` unmoved — which is how `ack` expresses "no pending edits"; it is not an error. The commit ref is hardcoded `Some("HEAD")` rather than a parameter: all eleven audited commit sites target `HEAD`, and a parameter would be generality nobody requested.

Deliberately rejected during design: an `EmptyPolicy` enum (no caller needs `AllowEmpty`) and a `ScopedPath { label, rel_path }` struct (only `ack` needs stem labels for its commit summary, and it keeps that pairing locally — every other caller would pass the filename twice into a vestigial field). The "which paths differ from `HEAD`" probe also stays in `ack`: that decides *whether* to commit, not how to build one, and folding it in would make every caller pay for a status walk it does not need.

Tree construction: seed a fresh `git2::Index::new()` via `read_tree(HEAD tree)` — never `repo.index()`. That is the scope-discipline guarantee: content the user already staged for unrelated paths is invisible and cannot ride in. A fresh index has no workdir association so `add_path` does not work on it; overlay via `repo.blob()` plus a manual `IndexEntry`, reproducing the field values of the three existing copies exactly (`IndexTime::new(0,0)`, zeroed dev/ino/uid/gid, mode `0o100_644`, `bytes.len() as u32` with a `CAST:` annotation). Preserve the empty-repo case: no `HEAD` means an empty scratch index and a parentless commit.

Then the critical step: after `repo.commit(...)`, load `repo.index()`, `add_path` each of `paths` and nothing else, and `write()`. `add_path` rather than `add_all` is what preserves scope discipline for the on-disk index too — unrelated staged entries survive and stay committable by a later manual `git commit`. `add_path` re-reading from the working tree is desirable: it stamps real `stat` data so git need not re-hash on the next `git status`.

No per-path missing-file tolerance — propagate the error and document that, because `finish_cycle`'s roadmap-ref staging depends on doing its own existence filtering and silently swallowing a missing file there would change behaviour.
**Deliverables**: `skills/umbod/scripts/umbod/src/git_ops.rs` — new `pub fn commit_scoped`, extended module doc paragraph, and additions to the existing `#[cfg(test)] mod tests` covering index consistency, scope discipline, empty-`paths`, missing-path error, and the empty-repo parentless case. Cleanliness failures must print the `HEAD`/index/worktree blob triple, the decomposition that distinguishes a phantom-stale index from a genuine edit.
**Consistency Checks**: `cargo build && cargo clippy --all-targets && cargo test` (expected: PASS)
**Commit**: `refactor(umbod-git-ops): add a scoped-commit primitive that keeps the on-disk index consistent`
