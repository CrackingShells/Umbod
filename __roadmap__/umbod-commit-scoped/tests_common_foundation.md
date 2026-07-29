# Shared test fixtures and cleanliness assertion

**Goal**: Introduce `tests/common/` (the suite has no shared-fixture mechanism at all) carrying the byte-identical duplicated fixtures plus the cleanliness assertion this whole campaign is verified with.
**Pre-conditions**:
- [x] Baseline `cargo test` = 923 passed / 0 failed recorded, for before/after comparison
**Success Gates**:
- ⬜ `cargo test` ≥923 passed / 0 failed — no test silently skipped or defanged
- ⬜ `assert_repo_clean_tracked` / `_untracked` exist and print the `HEAD`/index/worktree blob triple on failure
- ⬜ A self-test proves both assertions PANIC on a synthetically stale index and do NOT panic on a clean repo
- ⬜ 16 copies of `init_repo_with_main_commit` reduced to one
- ⬜ No divergent-signature fixture family merged without its divergence captured as a parameter
**References**: [R01 Test Definition](../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risks R5 (fixture merge defangs an assertion) and R6 (assertion gives a false pass)

## Step 1: Create `tests/common/` and move only the byte-identical primitives
**Goal**: A shared fixture module that removes ~35 duplicate definitions without changing any existing test's semantics.
**Implementation Logic**:
Rust compiles each `tests/*.rs` as its own crate, so the mechanism is a directory `tests/common/mod.rs` — cargo's documented convention, which unlike `tests/common.rs` is not itself collected as a test binary. Consumers add `mod common;`. No `#[path]` attribute and no new dev-dependencies. `common/mod.rs` needs `#![allow(dead_code)]`: it compiles independently into every test binary, so helpers a given file does not use would otherwise warn.

Move in ONLY the families verified byte-identical first, by actual `diff`, not assumption: `init_repo_with_main_commit` (16 copies), `default_status` (9), `git_cli_available` (6), `umbod_bin` (3), `force_state` (3), `head_commit_message` (2), and `arrange_topic` (2, once the primitives it composes are in).

Reconcile exactly one divergent family, by parameter: `write_test_gitignore` becomes `write_gitignore(root, extra_lines)`. Two copies write `.umbod/ wl.md draft.md`; `cmd_next_begin_flow.rs:68` writes only `.umbod/`. Before landing, grep every consumer for `wl.md` and `draft.md` — if any test depends on either surfacing as untracked, a naive merge would defang that assertion with nothing turning red.

Leave the genuinely divergent families in place, each with a doc comment recording that the divergence is intentional: `scaffold_topic_*` (8 copies, 3 signatures — `cmd_show`/`cmd_wake_diff` deliberately leave the scaffold uncommitted because their tests are about dirty state), `checkout_topic_branch` (9 copies, 3 incompatible signatures), `make_topic` (the `(root, slug, TopicState)` and `(root)` variants are name collisions, not duplicates — merging them would be a category error), and `commit_workdir` (`cmd_identity.rs:123` takes an explicit identity BECAUSE it tests attribution; routing it through a hardcoded-identity helper would silently strip that coverage).

`cmd_ack.rs:164-166` objects to sharing: "kept inline rather than shared via `#[path]` so the cmd_ack suite stays self-contained." Override it narrowly, with the reason in the commit message — that objection was about `#[path]`'s footguns, which `tests/common/` does not have, and only fixture plumbing moves. `scaffold_topic_on_main`, `tree_paths`, and `head_oid_hex` stay inline because they are what make that suite legible standalone.
**Deliverables**: `skills/umbod/scripts/umbod/tests/common/mod.rs` (`pub mod` re-exports, `#![allow(dead_code)]`), `tests/common/repo.rs` (`init_repo_with_main_commit`, `git_cli_available`, `head_commit_message`, `umbod_bin`, `commit_workdir`), `tests/common/topic.rs` (`default_status`), `tests/common/branch.rs` (`force_state`, `arrange_topic`, `write_gitignore`); `mod common;` added to each consuming test file with its local copies deleted.
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `test(umbod-fixtures): introduce tests/common and de-duplicate the identical fixtures`

## Step 2: Add the cleanliness assertion and prove it can fail
**Goal**: The load-bearing assertion of this campaign, with a diagnostic good enough to debug a failure and a self-test proving it is not vacuous.
**Implementation Logic**:
Two named functions rather than one boolean-parameterised one, so call sites are self-documenting: `assert_repo_clean_tracked(repo, context)` with `include_untracked(false)`, and `assert_repo_clean_untracked(repo, context)` with `include_untracked(true)`; both `include_ignored(false)`.

The split is forced by a real fixture hazard, not style. `reset_stall_counter` (`src/state.rs:700-735`) writes `<topic_root>/.umbod/`, and only some fixtures plant the `.umbod/` ignore rule. `cmd_ack.rs`, `cmd_inbox_ack.rs`, and `cmd_begin_cycle.rs` plant none, so those must use the tracked-only form; `cmd_begin_cycle.rs:859`'s existing tracked-only scoping is a consequence of this, not an oversight. Fixtures that run production `run_init` inherit the rule and can use the stricter form.

A bare `assert!(statuses.is_empty())` reports "1 dirty entry" and explains nothing. On failure, print per offending path: the porcelain-style flags, and the `HEAD`/index/worktree blob OIDs with their three pairwise equality results. That triple is how this bug was diagnosed and it is what separates a phantom-stale index (`HEAD == worktree`, index differs) from a genuine unresolved edit (all three differ). `context` is a caller-supplied label folded into the panic message so a failure inside shared code still names which command's invariant broke.

The assertion becomes load-bearing across a dozen tests, so it needs its own falsifiability proof: construct a repo, commit a file, hand-corrupt the on-disk index to synthesise the phantom-`MM` shape without going through any `umbod` command, and assert the helper panics — and that it does not on a clean repo. An assertion that always passes is worse than none, which is precisely the failure this suite already shipped.
**Deliverables**: `skills/umbod/scripts/umbod/tests/common/cleanliness.rs` — `assert_repo_clean_tracked`, `assert_repo_clean_untracked`, private `flags_to_short_str` and blob-triple formatter; `tests/common_cleanliness_selftest.rs` — the panics-on-stale-index / passes-on-clean pair.
**Consistency Checks**: `cargo test --test common_cleanliness_selftest && cargo test` (expected: PASS)
**Commit**: `test(umbod-fixtures): add a repository-cleanliness assertion with a blob-triple diagnostic`
