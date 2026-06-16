# LLM inbox-ack authorship

**Goal**: The inbox-ack commit carries the agent identity, overridable by `--author`.
**Pre-conditions**:
- [ ] `identity_module` done — `agent_signature` and `AuthorOverride` available
**Success Gates**:
- ⬜ `cargo build` + existing suite green
- ⬜ Smoke: with `wkas.agent.*` set, the inbox-ack commit shows the agent author
**References**: [R01 plan](../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — site→role map (inbox-ack → agent)

## Step 1: Resolve agent signature and add --author on inbox-ack
**Goal**: Wire the agent identity into the standalone inbox-ack commit.
**Implementation Logic**:
Add `author: Option<String>` to the `inbox-ack` arm in `src/cli.rs`; parse in `src/main.rs` to `Option<AuthorOverride>` (error → `E_ARGUMENT`) and thread into the handler. At `src/commands/llm/inbox_ack.rs:635`, replace `git2::Signature::now("wkas", "wkas@invalid.local")` with `crate::identity::agent_signature(repo, override.as_ref())?`. `inbox-ack` uses none of the shared cycle helpers, so this leaf is independent of `llm_cycle`.
**Deliverables**: `src/cli.rs` (inbox-ack gains `--author`), `src/main.rs` (parse + dispatch), `src/commands/llm/inbox_ack.rs` (commit site calls `agent_signature`)
**Consistency Checks**: `cargo test` and `wkas inbox-ack --help` shows `--author` (expected: PASS)
**Commit**: `feat(wkas-commit-identity): attribute inbox-ack commit to the agent`
