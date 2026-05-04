# Pre-commit hook installer

**Goal**: Confirm the pre-commit hook installer wired into `wkas init` is bullet-proof — runs `wkas validate` on every commit, blocks malformed STATUS or hand-written cycle dirs, and behaves idempotently.
**Pre-conditions**:
- [ ] Branch `task/precommit-hook-integration` from `milestone/working-async-skill`
- [ ] `git_ops::install_precommit_hook` exists (from `module_git_ops` Step 4)
- [ ] `wkas validate` exists (from `cmd_pi_read`)
**Success Gates**:
- ✅ `wkas init` produces a working `.git/hooks/pre-commit` that exits non-zero when `wkas validate` reports any violation
- ✅ Idempotent: running `wkas init` for a second topic in the same project doesn't duplicate or overwrite the hook
- ✅ Conflict path: pre-existing un-managed hook is detected; `--force-hook` overrides
- ✅ Hook works on macOS (zsh/bash) and Linux (bash); Windows behavior documented but deferred
**References**: [R01 §pre-commit hook / §What the CLI enforces](../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: End-to-end hook test in temp repo

**Goal**: Demonstrate the hook actually blocks bad commits.

**Implementation Logic**:
1. Integration test in `tests/precommit_e2e.rs`:
   - Create temp git repo, run `wkas init test-topic`.
   - Confirm `.git/hooks/pre-commit` exists, mode 0755, contains `# wkas-managed` marker.
   - Make a clean commit on `topic/test-topic` — confirm hook runs `validate` and passes.
   - Manually corrupt `__threads__/test-topic/STATUS.md` (set invalid `state` value), `git add`, `git commit` — confirm commit is rejected with the validation error in stderr.
   - Restore STATUS, confirm subsequent commit succeeds.
   - Manually create a hand-written `cycles/cycle-000/` dir without going through `wkas finish-cycle`, attempt commit — confirm rejection (validate detects orphan).
2. Mark test `#[cfg_attr(not(unix), ignore)]` since hook is shell-based.

**Deliverables**: `tests/precommit_e2e.rs` (~80 LOC, a single comprehensive integration test).
**Consistency Checks**: `cargo test --release precommit_e2e` (expected: PASS)
**Commit**: `test(working-async): end-to-end pre-commit hook integration test`

---

## Step 2: Conflict + force-override path

**Goal**: Test the unmanaged-hook-conflict path.

**Implementation Logic**:
1. Test in `tests/precommit_conflict.rs`:
   - Pre-write a custom `.git/hooks/pre-commit` (no `# wkas-managed` marker), then run `wkas init` — confirm refusal with `ConflictRequiresForce`.
   - Run `wkas init --force-hook` — confirm overwrite + log message indicates the previous hook was replaced.
2. Document the recovery procedure in the leaf's deliverable (a short README inside the cycle's eventual ARTIFACTS, but for the roadmap leaf: just confirm test passes).

**Deliverables**: `tests/precommit_conflict.rs` (~40 LOC).
**Consistency Checks**: `cargo test --release precommit_conflict` (expected: PASS)
**Commit**: `test(working-async): pre-commit hook conflict and force-override paths`
