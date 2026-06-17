# Resolver and gate

**Goal**: Introduce a single working-branch resolver and make the HEAD gate read it instead of the literal `main`.
**Pre-conditions**:
- [ ] `cargo build` green on the current tree
**Success Gates**:
- ⬜ `cargo test --lib working_branch` passes (resolver unit test) `[run]`
- ⬜ `cargo build` green with `assert_head_on_main` renamed and every caller updated `[run]`
- ⬜ No `assert_head_on_main` symbol remains: `! grep -rn "assert_head_on_main" src/` `[static]`
**References**: `src/identity.rs` §`config_pair`/`resolve` (lines 112-144, both-or-nothing git-config read precedent to mirror); `src/git_ops.rs` §`assert_head_on_main` (lines 126-170, the gate to generalize — its `# Errors` and `// BORROW` annotations)

## Step 1: working_branch resolver
**Goal**: Add an infallible resolver for the PI working branch from git config, defaulting to `main`.
**Implementation Logic**:
In `src/git_ops.rs`, add `#[must_use] pub fn working_branch(repo: &Repository) -> String`. It returns the value of git config key `wkas.pi.branch` (trimmed) when present and non-empty; on a missing key, empty/whitespace value, or any config-read error it returns `"main"`. Mirror the both-or-nothing fall-through idiom of `identity.rs`: factor a private `fn working_branch_config(repo: &Repository) -> Option<String>` (reads `repo.config().ok()?.get_string("wkas.pi.branch").ok()?`, trims, returns `None` if empty) wrapped by the `pub fn` that applies the `"main"` default. Annotate the `&str`→owned conversion with a `// BORROW:` comment. The doc comment must state the full fall-through contract and use plain backticks (not intra-doc links) for `wkas.pi.branch`/`main`; do NOT add a `# Errors` section (return type is `String`, infallible). `#[must_use]` is mandatory to avoid `clippy::must_use_candidate` under `#![deny(warnings)]`. Add a `#[cfg(test)]` case proving the default is `main` when the key is unset, and the configured value is returned when `wkas.pi.branch` is set (use a temp repo / `repo.config().set_str`).
**Deliverables**: `src/git_ops.rs` (`working_branch`, `working_branch_config`, `#[cfg(test)]` test e.g. `working_branch_defaults_to_main` + `working_branch_reads_config`)
**Consistency Checks**: `cargo test --lib working_branch` (expected: PASS)
**Commit**: `feat(wkas-pi-branch-config): add working_branch resolver`

## Step 2: generalize the HEAD gate
**Goal**: Make the PI HEAD gate compare against the resolved working branch and propagate the rename to all callers.
**Implementation Logic**:
Rename `assert_head_on_main` → `assert_head_on_working_branch` in `src/git_ops.rs`, keeping the signature `(repo: &Repository) -> Result<()>`. Internally resolve `let expected = working_branch(repo);` and compare HEAD's shorthand against `expected`. Update: the prose body (lines 126-142, esp. "compares it against the literal `main`"), the `# Errors` section (lines 144-152 — reword hardcoded `main` to "the configured working branch (default `main`, overridable via `wkas.pi.branch`)" while keeping both existing error paths and bullet format), the `WkasError::Refused` message to name the resolved branch and the `git checkout <branch>` hint, and the recovery hint. Keep the existing `// BORROW` on `shorthand()` and the intra-doc link to `assert_head_on_topic_branch`. Then update every caller — the import and call in all PI/shared command files that currently call `assert_head_on_main` (`commands/pi/{ack,inbox,pause,resume,reopen,close,priority,repair}.rs`, `commands/shared/questions.rs`) — a mechanical name swap only, no argument change. Build must stay green. (The `WkasError::Refused` string's pre-existing sentence-case/period style is out of scope; do not restyle it.)
**Deliverables**: `src/git_ops.rs` (`assert_head_on_working_branch` replacing `assert_head_on_main`, updated doc + `# Errors` + diagnostic), updated callers in `commands/pi/ack.rs`, `commands/pi/inbox.rs`, `commands/pi/pause.rs`, `commands/pi/resume.rs`, `commands/pi/reopen.rs`, `commands/pi/close.rs`, `commands/pi/priority.rs`, `commands/pi/repair.rs`, `commands/shared/questions.rs`
**Consistency Checks**: `cargo build && ! grep -rn "assert_head_on_main" src/` (expected: PASS)
**Commit**: `refactor(wkas-pi-branch-config): gate HEAD on configured working branch`
