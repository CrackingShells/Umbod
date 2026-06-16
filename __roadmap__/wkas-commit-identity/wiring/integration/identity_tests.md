# Identity attribution tests

**Goal**: Lock the full role→identity attribution matrix with integration tests.
**Pre-conditions**:
- [ ] `pi_commands`, `llm_cycle`, `llm_inbox_ack` all done
**Success Gates**:
- ⬜ `cargo test --test cmd_identity` green
- ⬜ `cargo clippy --all-targets -- -D warnings` clean
**References**: [R01 plan](../../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — Tests section; existing harness pattern in `tests/cmd_finish_cycle.rs`

## Step 1: PI-command author assertions
**Goal**: Prove PI commands carry `user.*` and honor `--author`.
**Implementation Logic**:
New `tests/cmd_identity.rs`. Using the existing temp-repo harness (set `user.name`/`user.email`), assert that `init`, `ack`, `priority`, and a state-change commit are authored by the configured `user.*`. Add one case passing `--author "Someone <s@x>"` and assert the commit author matches the override.
**Deliverables**: `tests/cmd_identity.rs` (`pi_commands_use_user_config`, `pi_command_author_override`)
**Consistency Checks**: `cargo test --test cmd_identity pi_` (expected: PASS)
**Commit**: `test(wkas-commit-identity): assert PI-command commit authorship`

## Step 2: Agent-command author assertions + fallback isolation
**Goal**: Prove agent commands carry `wkas.agent.*` / `--author`, and the fallback never leaks `user.*`.
**Implementation Logic**:
With `user.*` set but `wkas.agent.*` set to a distinct identity, run begin-cycle/finish-cycle/inbox-ack and assert the close-cycle commit, both merges, the `refs/wkas/*` snapshot+hash refs, and the inbox-ack commit are authored by `wkas.agent.*`. Add a `--author` override case. Add a case with `wkas.agent.*` unset (but `user.*` set) asserting the agent fallback is `wkas`, NOT the `user.*` value.
**Deliverables**: `tests/cmd_identity.rs` (`agent_commands_use_wkas_agent_config`, `agent_command_author_override`, `agent_fallback_is_wkas_not_user`)
**Consistency Checks**: `cargo test --test cmd_identity agent_` (expected: PASS)
**Commit**: `test(wkas-commit-identity): assert agent-command authorship and fallback isolation`

## Step 3: Malformed --author rejection
**Goal**: Prove a malformed `--author` exits with `E_ARGUMENT`.
**Implementation Logic**:
Add a case invoking a command with `--author "no-brackets"` and assert exit code 8 (`E_ARGUMENT`). Run `cargo clippy --all-targets -- -D warnings` and resolve any lint surfaced by the new wiring.
**Deliverables**: `tests/cmd_identity.rs` (`malformed_author_is_e_argument`)
**Consistency Checks**: `cargo test --test cmd_identity && cargo clippy --all-targets -- -D warnings` (expected: PASS)
**Commit**: `test(wkas-commit-identity): reject malformed --author with E_ARGUMENT`
