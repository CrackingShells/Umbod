# Add Shared Path Validation Helper

**Goal**: Introduce one shared `src/paths.rs` module ending the duplicated cwd-absolutize logic, consumed by three independent downstream leaves.
**Pre-conditions**:
- [ ] `skills/umbod/scripts/umbod/src/config.rs`'s `absolutize_if_relative` (lines ~144-152) and `src/commands/discover.rs`'s `absolutize_for_comparison` (lines ~256-270) both still exist as near-duplicate private helpers (confirmed this session)
**Success Gates**:
- ⬜ `cargo test --lib` passes with new unit tests covering `paths::absolutize`'s relative-path branch and `paths::require_existing_dir`'s both outcomes
**References**: plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 3; `__reports__/umbod-path-validation/00-notice_v0.md`

## Step 1: Add the module
**Goal**: Land `src/paths.rs` with `absolutize` and `require_existing_dir`, wired into the crate's module tree.
**Implementation Logic**:
Add a new flat top-level module `src/paths.rs` (matching this crate's existing style — no generic `util.rs` grab-bag exists; mirror how `src/selection.rs`/`src/fs_util.rs` are declared in both `src/lib.rs` and `src/main.rs`). It exposes `pub(crate) fn absolutize(path: &Path) -> Result<PathBuf>` (cwd-join only, never canonicalizes — this is the single source of truth that will later replace both `config::absolutize_if_relative` and `discover::absolutize_for_comparison`, though this leaf does NOT touch those two files itself — that happens in the downstream leaves that consume this module) and `pub(crate) fn require_existing_dir(path: &Path) -> Result<PathBuf, NotADirectory>` where `NotADirectory` is a new `#[derive(Debug, Clone, thiserror::Error)]` struct with `#[error("`{0}` does not exist or is not a directory")]`. `thiserror` is already a crate dependency (used by `UmbodError` itself) — no `Cargo.toml` edit needed. Do NOT add a blanket `From<NotADirectory> for UmbodError` impl — each of this helper's three downstream consumers maps the error into a different `UmbodError` variant depending on context (mirroring the existing `TopicMatchError`/`map_topic_match_error` pattern already used twice in this crate, e.g. `src/commands/pi/answer.rs:225-232`). Pin the exact wording: `NotADirectory`'s `Display` message must contain both the substrings "does not exist" and "not a directory" verbatim — a downstream leaf's existing test assertions depend on this exact wording, not just on the error type.
**Deliverables**: `src/paths.rs` (new: `absolutize`, `NotADirectory`, `require_existing_dir`, plus `#[cfg(test)] mod tests` covering both a relative and an absolute input to `absolutize`, and both outcomes of `require_existing_dir`), `src/lib.rs` (add module declaration), `src/main.rs` (add matching module declaration)
**Consistency Checks**: `cargo test --lib paths` (expected: PASS)
**Commit**: `feat(paths): add shared absolutize/require_existing_dir helper`

## Step 2: Confirm the crate still builds clean
**Goal**: Verify the new module doesn't break anything by its mere presence before downstream leaves start consuming it.
**Implementation Logic**:
Since nothing calls into `src/paths.rs` yet in this leaf, `cargo build` may warn about unused `pub(crate)` items — that's expected and fine (three downstream leaves will consume them next), but the build must not fail or warn about anything else new.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `chore(paths): confirm clean build ahead of downstream consumers`
