# Retype Discover Root Check

**Goal**: `discover <path>`'s root-existence check returns a typed `UmbodError::NotFound` instead of a bare `anyhow!`, with identical message wording.
**Pre-conditions**:
- [ ] `add_shared_path_validation_helper.md` merged — `paths::require_existing_dir`/`paths::absolutize` available
**Success Gates**:
- ⬜ `cargo test --test cmd_discover` passes unchanged (existing substring assertions keep matching the new message)
**References**: `__reports__/umbod-path-validation/00-notice_v0.md`; plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 5

## Step 1: Retype the root check and consolidate the duplicate helper
**Goal**: Replace the bare `anyhow!` and the duplicated absolutize helper with the shared module.
**Implementation Logic**:
In `src/commands/discover.rs`'s `scan_candidates`, replace the `if !path.is_dir() { return Err(anyhow::anyhow!(...)) }` check (around line 297) with a call to `paths::require_existing_dir`, mapped to `UmbodError::NotFound(e.to_string())`. This is single-tier only — do NOT add an `is_umbod_project`/`__threads__/` requirement here, since `discover`'s root is meant to be scanned for umbod projects, not required to already be one. Replace the local `absolutize_for_comparison` helper's body with a call to `paths::absolutize`, keeping its own signature/call sites unchanged. Because `paths::require_existing_dir`'s error wording was pinned (in the helper leaf) to contain both "does not exist" and "not a directory", the existing tests `tests/cmd_discover.rs`'s `nonexistent_path_is_a_clear_nonzero_error`/`file_path_is_a_clear_nonzero_error` (lines ~405-429, asserting `code != 0` plus those exact substrings) should pass unchanged — verify this rather than assuming it, and report a finding if the wording doesn't actually match.
**Deliverables**: `src/commands/discover.rs` (`scan_candidates`'s root check, `absolutize_for_comparison`)
**Consistency Checks**: `cargo test --test cmd_discover` (expected: PASS)
**Commit**: `fix(discover): return typed E_NOTFOUND for a missing/non-directory root`
