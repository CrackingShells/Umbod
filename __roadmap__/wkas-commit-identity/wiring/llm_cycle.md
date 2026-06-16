# LLM cycle authorship

**Goal**: Cycle-path commits (snapshot, both merges, cycle-hash, close-cycle) carry the agent identity.
**Pre-conditions**:
- [ ] `identity_module` done — `agent_signature` and `AuthorOverride` available
**Success Gates**:
- ⬜ `cargo build` + existing suite green
- ⬜ Smoke: with `wkas.agent.*` set, the close-cycle commit, both `--no-ff` merges, and the `refs/wkas/*` snapshot/hash refs show the agent author
**References**: [R01 plan](../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — site→role map (agent sites); shared-helper caller facts

## Step 1: Thread a caller-supplied signature through the cycle git helpers
**Goal**: Make the three shared helpers identity-agnostic so callers choose the author.
**Implementation Logic**:
Add a `sig: &git2::Signature` parameter to `merge_no_ff` (`src/git_ops.rs:756` site), `write_pi_snapshot` (`src/git_ops.rs:258` site), and `store_cycle_hash` (`src/cycles.rs:763` site); use the passed `sig` for their `repo.commit(...)` calls instead of synthesizing one. Update all four call sites — `begin_cycle.rs:146` (merge) and `:431` (snapshot), `finish_cycle.rs:414` (merge) and `:295` (hash) — to pass `crate::identity::agent_signature(repo, None)?`. This single step keeps the tree compiling because `merge_no_ff`'s two callers change together.
**Deliverables**: `src/git_ops.rs` (`merge_no_ff`, `write_pi_snapshot` gain `sig` param), `src/cycles.rs` (`store_cycle_hash` gains `sig` param), `src/commands/llm/{begin_cycle.rs,finish_cycle.rs}` (4 call sites pass `agent_signature`)
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `refactor(wkas-commit-identity): thread caller signature through cycle git helpers`

## Step 2: Honor --author / wkas.agent.* on begin-cycle and finish-cycle
**Goal**: Resolve the agent identity (with override) for every cycle-path commit.
**Implementation Logic**:
Add `author: Option<String>` to the `begin-cycle` and `finish-cycle` arms in `src/cli.rs`; parse in `src/main.rs` to `Option<AuthorOverride>` (error → `E_ARGUMENT`) and thread into the two handlers. Resolve `agent_signature(repo, override.as_ref())?` once per handler and pass it to the helpers from Step 1 and to the close-cycle direct commit (`finish_cycle.rs:840`).
**Deliverables**: `src/cli.rs` (begin-cycle + finish-cycle gain `--author`), `src/main.rs` (parse + dispatch), `src/commands/llm/{begin_cycle.rs,finish_cycle.rs}` (resolve `agent_signature` with override; close-cycle commit uses it)
**Consistency Checks**: `cargo build` and `wkas finish-cycle --help` shows `--author` (expected: PASS)
**Commit**: `feat(wkas-commit-identity): attribute LLM cycle commits to the agent`
