# inbox-ack: de-duplicate onto commit_scoped

**Goal**: Delete `inbox_ack`'s private copy of the overlay-and-refresh logic and route `commit_inbox_ack` through `commit_scoped`, with zero observable behaviour change.
**Pre-conditions**:
- [ ] `git_ops::commit_scoped` and `tests/common/` merged
**Success Gates**:
- ⬜ `overlay_path_into_scratch` and the manual two-path refresh are both deleted from `inbox_ack.rs`
- ⬜ `cargo test --test cmd_inbox_ack` green with NO assertion changed except the added cleanliness one
- ⬜ `cmd_inbox_ack_commits_inbox_clear_and_archive` additionally asserts `assert_repo_clean_tracked`
- ⬜ The archive path under `cycles/cycle-NNN/` is still committed correctly — `commit_scoped` must not assume topic-root paths
- ⬜ `cmd_inbox_ack_no_commit_when_no_items` still makes no commit
- ⬜ `cargo test` ≥923 passed / 0 failed
**References**: [R01 Test Definition](../../../__reports__/umbod_commit_scoped/00-test_definition_v0.md) — risks R2 and R4

## Step 1: Route `commit_inbox_ack` through `commit_scoped`
**Goal**: The last copy of the pattern is gone; `git_ops` is the only place it exists.
**Implementation Logic**:
`inbox_ack` is already correct — it carries the post-commit refresh (`inbox_ack.rs:679-690`). Pure de-duplication; the success criterion is that nothing observable changes.

Delete `overlay_path_into_scratch` (`inbox_ack.rs:707`) and the two `add_path` refresh calls, passing `[inbox_rel, archive_rel]` to `commit_scoped` instead. The one property to watch: the archive path is `__threads__/<slug>/cycles/cycle-NNN/INBOX-consumed.md` — under a cycle subdirectory, not the topic root. `commit_scoped` is specified to assume nothing beyond "repo-relative path", and this migration is what proves that in practice. The existing test asserts the archive blob's content from the commit tree, so a path-handling regression surfaces there.

`commit_inbox_ack` returns `(Option<String>, Vec<String>)`; compose it from `commit_scoped`'s `Option<Oid>` via `oid.map(|o| o.to_string())` so the no-items path keeps returning `None` and makes no commit.

This command uses `identity::agent_signature` (LLM-attributed) where `ack`/`init` use `pi_signature` (PI-attributed). That difference is carried entirely by the `sig` parameter and is exactly why `commit_scoped` takes a `&git2::Signature<'_>` rather than resolving identity itself — `tests/cmd_identity.rs` pins the attribution and must stay green.

Then strengthen the existing commit-audit test rather than adding one: `cmd_inbox_ack.rs:342` `cmd_inbox_ack_commits_inbox_clear_and_archive` already asserts HEAD advances by exactly one commit, the message prefix, the tree paths, the cleared INBOX blob, and the archive content. Add `assert_repo_clean_tracked` — tracked-only, because `make_topic_in_repo` (`inbox_ack.rs` tests, `:314`) plants no `.gitignore`.
**Deliverables**: `skills/umbod/scripts/umbod/src/commands/llm/inbox_ack.rs` — `commit_inbox_ack` rewritten to call `crate::git_ops::commit_scoped`, `overlay_path_into_scratch` deleted, manual refresh deleted; `tests/cmd_inbox_ack.rs` — `mod common;`, `assert_repo_clean_tracked` added to the commit-audit test.
**Consistency Checks**: `cargo test --test cmd_inbox_ack --test cmd_identity && cargo test` (expected: PASS)
**Commit**: `refactor(umbod-inbox-ack): route the consume commit through the shared scoped-commit primitive`
