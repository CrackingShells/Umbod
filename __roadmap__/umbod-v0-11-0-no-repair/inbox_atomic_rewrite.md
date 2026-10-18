# Inbox Atomic Rewrite

**Goal**: inbox-ack (and `clear_inbox`) replace INBOX.md atomically under a lock that every INBOX writer shares, so a crash or a concurrent append can never lose PI entries.
**Pre-conditions**:
- [ ] Task branch cut from the integration tip after the coordinator pre-step; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign README Gotchas read in full
**Success Gates**:
- ⬜ `inbox_ack.rs` no longer calls `set_len(0)` on INBOX.md (`! git grep -n "set_len(0)" -- src/commands/llm/inbox_ack.rs src/topics.rs`)
- ⬜ `append_inbox`, `clear_inbox` and `ack_under_lock` all lock `<topic_root>/.umbod/inbox.lock` (one shared helper)
- ⬜ The concurrency test (appenders racing an ack) finds every appended entry in INBOX.md or the archive, 20 iterations in a row
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes
**References**: `src/commands/llm/inbox_ack.rs:439-542` `ack_under_lock` (truncate window `:533-537`, inode comment `:528-531`); `src/topics.rs:261` `append_inbox`, `:354` `clear_inbox`; `src/fs_util.rs:30` `write_atomic`; `src/commands/llm/finish_cycle.rs:898` `acquire_cycle_lock` (sidecar-lock precedent)

## Step 1: Pin atomic replacement and lossless concurrency
**Goal**: Fail today on the in-place truncate and on any lock that does not cover all writers.
**Implementation Logic**:
In `tests/cmd_inbox_ack.rs` STRENGTHEN `cmd_inbox_ack_concurrent_append_survives_under_flock` to loop 20 iterations with several appender threads racing one ack, asserting every appended entry appears exactly once across INBOX.md + the archive. Add `cmd_inbox_ack_replaces_inbox_atomically`: record INBOX.md's inode (`std::os::unix::fs::MetadataExt::ino`) before an ack that keeps at least one entry; after the ack the inode differs (rename-based replacement) and the kept entries are byte-exact. The inode test is red today (in-place rewrite keeps the inode). Mirror both for `topics::clear_inbox` in `tests/topics_io.rs` only if that function stays reachable; if it has no production caller, say so in the report rather than testing dead code.
**Deliverables**: `tests/cmd_inbox_ack.rs` — strengthened `cmd_inbox_ack_concurrent_append_survives_under_flock`, new `cmd_inbox_ack_replaces_inbox_atomically`
**Consistency Checks**: `cargo test --test cmd_inbox_ack` (expected: FAIL)
**Commit**: `test(inbox): pin atomic INBOX replacement under concurrent appends`

## Step 2: Shared sidecar lock and atomic write
**Goal**: Lock a stable file, then replace INBOX.md with temp-file-plus-rename.
**Implementation Logic**:
Add `pub(crate) fn lock_inbox(topic: &Topic) -> Result<InboxLock>` (in `topics.rs`, `fs2::FileExt::lock_exclusive` on `<topic.root>/.umbod/inbox.lock`, `create_dir_all` for `.umbod/`). Locking the INBOX.md inode itself breaks once the file is renamed (an appender blocked on the old inode would write to an unlinked file), which is why the lock moves to a sidecar. Take it in `append_inbox`, `clear_inbox` and `ack_under_lock`; replace the truncate-and-rewrite (`inbox_ack.rs:532-540`) and `clear_inbox`'s equivalent with `crate::fs_util::write_atomic`. The archive append stays append-only and is written first. Update the inode comment.
**Deliverables**: `src/topics.rs` — `lock_inbox`, `InboxLock`, `append_inbox`/`clear_inbox` under the sidecar lock; `src/commands/llm/inbox_ack.rs` — `ack_under_lock` using `lock_inbox` + `write_atomic`
**Consistency Checks**: `cargo test --test cmd_inbox_ack` (expected: PASS); `cargo test --test topics_io --test cmd_inbox` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(inbox): replace INBOX.md atomically under a shared sidecar lock`
