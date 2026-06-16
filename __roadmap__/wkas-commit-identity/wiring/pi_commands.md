# PI command authorship

**Goal**: PI-command commits carry the PI's git identity, overridable by `--author`.
**Pre-conditions**:
- [ ] `identity_module` done — `pi_signature` and `AuthorOverride` available
**Success Gates**:
- ⬜ `cargo build` + existing suite green
- ⬜ Smoke: with `user.*` configured, `init`/`ack`/`priority`/a state-change commit show the configured author in `git log --format='%an <%ae>'`
**References**: [R01 plan](../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — site→role map (PI sites)

## Step 1: Resolve PI signature at the four PI commit sites
**Goal**: Replace the hardcoded `wkas` signature with `pi_signature` in PI handlers.
**Implementation Logic**:
At `src/commands/pi/init.rs:446`, `ack.rs:332`, `priority.rs:156`, and `state_change.rs:110`, replace `git2::Signature::now("wkas", "wkas@invalid.local")` with `crate::identity::pi_signature(repo, None)?`. No flag plumbing yet — passing `None` resolves to `user.*` (or synthetic fallback), which the existing tests (`user.* = wkas-test`) satisfy without author assertions.
**Deliverables**: edits to `src/commands/pi/{init.rs,ack.rs,priority.rs,state_change.rs}` (each commit site calls `pi_signature`)
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `refactor(wkas-commit-identity): resolve PI commit identity from git config`

## Step 2: Add the --author override to the 7 PI commands
**Goal**: Let PI commands override the resolved identity per-invocation.
**Implementation Logic**:
Add `author: Option<String>` to the `init`, `ack`, `priority`, `pause`, `resume`, `reopen`, `close` command arms in `src/cli.rs`. In `src/main.rs` dispatch, parse it via `identity::AuthorOverride::parse` (mapping a parse error to the `E_ARGUMENT` exit) into `Option<AuthorOverride>` and thread it into each PI handler, replacing the `None` passed to `pi_signature` in Step 1. The four state-change verbs share `state_change.rs`, so the override threads through that single helper.
**Deliverables**: `src/cli.rs` (7 arms gain `--author`), `src/main.rs` (parse + dispatch), `src/commands/pi/{init.rs,ack.rs,priority.rs,state_change.rs}` (accept + forward `Option<AuthorOverride>`)
**Consistency Checks**: `cargo build` and `wkas init --help` shows `--author` (expected: PASS)
**Commit**: `feat(wkas-commit-identity): add --author override to PI commands`
