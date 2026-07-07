# Durable begin-cycle pi-reviewed flip (Bug #1)

**Goal**: Commit the `pi-reviewed → active` STATUS flip in begin-cycle so it survives `git checkout -- STATUS.md`.
**Pre-conditions**:
- [ ] Baseline `cargo test` green on the crate.
- [ ] Own task branch off current `claude/sleepy-visvesvaraya-64176d` HEAD.
**Success Gates**:
- ⬜ [run] `cargo test --test cmd_begin_cycle` green including `begin_cycle_commits_pi_reviewed_flip`.
- ⬜ [behavioral] test asserts: clean working tree post-begin-cycle; HEAD commit `chore(<slug>): consume pi-reviewed`; committed STATUS state `active`; state stays `active` after a hostile `git checkout -- STATUS.md`.
- ⬜ [run] `cargo clippy --all-targets -- -D warnings` clean.
**References**: plan §"Bug #1" (`~/.claude/plans/load-the-mac-os-quiet-lynx.md`); reuse `commit_close_cycle` libgit2 staging (`src/commands/llm/finish_cycle.rs:836-902`); `format_message`/`CommitType::Chore` (`src/commits.rs:112`)

## Step 1: Regression test (RED)
**Goal**: Lock the durability requirement before implementing.
**Implementation Logic**:
Add `begin_cycle_commits_pi_reviewed_flip` to `tests/cmd_begin_cycle.rs` using the existing `init_repo_with_main_commit` / `scaffold_topic_in_main` / `checkout_topic_branch` fixture. Scaffold a topic whose STATUS is committed as `pi-reviewed` on the topic branch; run begin-cycle; assert (a) clean tree, (b) HEAD commit message `chore(<slug>): consume pi-reviewed`, (c) committed STATUS state `active`, (d) after `git checkout -- STATUS.md` the on-disk state remains `active`. Test fails against current code (flip is uncommitted → 1d reverts to `pi-reviewed`).
**Deliverables**: `tests/cmd_begin_cycle.rs` — test fn `begin_cycle_commits_pi_reviewed_flip`.
**Consistency Checks**: `cargo test --test cmd_begin_cycle begin_cycle_commits_pi_reviewed_flip` (expected: FAIL)
**Commit**: `test(umbod-begin-cycle): assert pi-reviewed flip is committed durably`

## Step 2: Commit the flip (GREEN)
**Goal**: Make the flip durable via a reusable commit primitive.
**Implementation Logic**:
In `src/commands/llm/begin_cycle.rs`, after `write_status(&status_path, &next, &body)` (~line 294, inside the `if cur_status.state == TopicState::PiReviewed` block), stage + commit `STATUS.md` on HEAD reusing the `commit_close_cycle` libgit2 pattern (re-open repo at `project_root`, `index.add_path("__threads__/<slug>/STATUS.md")`, write tree, `repo.commit(Some("HEAD"), &sig, &sig, &msg, &tree, &[parent])`). Use the already-resolved `sig` from line 162 (`agent_signature`) — attributes to `umbod.agent.*`. Message via `format_message(CommitType::Chore, &resolved.slug, "consume pi-reviewed")`. Factor into private helper `commit_status_flip(project_root, slug, sig, commit_type, summary) -> Result<Oid>` (the canonical durable-STATUS primitive). Update the comment at lines 280-285 to state the flip is now committed durably (drop "rides the cycle's own commits / mirrors wake").
**Deliverables**: `src/commands/llm/begin_cycle.rs` — fn `commit_status_flip`; call site inside the pi-reviewed consume block; revised comment.
**Consistency Checks**: `cargo test --test cmd_begin_cycle begin_cycle_commits_pi_reviewed_flip` (expected: PASS)
**Commit**: `fix(umbod-begin-cycle): commit pi-reviewed→active flip so it survives checkout`

## Step 3: Verify (full suite + lint)
**Goal**: No regressions.
**Implementation Logic**:
Run the full crate test suite and clippy. Fix any fallout from the new helper/import.
**Deliverables**: (no new files) — green suite.
**Consistency Checks**: `cargo test && cargo clippy --all-targets -- -D warnings` (expected: PASS)
**Commit**: `test(umbod-begin-cycle): confirm full suite green after durable flip`
