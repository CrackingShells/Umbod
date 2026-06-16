# Authorship docs

**Goal**: Document the role-aware authorship model and the `--author` flag for operators.
**Pre-conditions**:
- [ ] `pi_commands`, `llm_cycle`, `llm_inbox_ack` all done (behavior settled)
**Success Gates**:
- ⬜ `docs/cli.md` documents the role→identity model, resolution precedence, `wkas.agent.*` setup, and names all 10 `--author` commands
- ⬜ A reference describes the one-time `git config wkas.agent.*` setup
**References**: [R01 plan](../../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — Docs & skill updates

## Step 1: Rewrite the CLI commit-conventions docs
**Goal**: Replace the stale commit-conventions text with a commit-authorship section.
**Implementation Logic**:
In `scripts/wkas/docs/cli.md`, rewrite the "Commit conventions" section into "Commit authorship": state the command-role model (PI commands → `user.*`; LLM commands → `wkas.agent.*`; both overridable by `--author`; synthetic `wkas` only when unconfigured), the resolution precedence per role, how to set `git config wkas.agent.name/email`, and list the 10 commands that accept `--author`. Correct the stale "three places" sentence.
**Deliverables**: `scripts/wkas/docs/cli.md` ("Commit authorship" section)
**Consistency Checks**: `grep -q 'wkas.agent' scripts/wkas/docs/cli.md` (expected: PASS)
**Commit**: `docs(wkas-commit-identity): document commit authorship model`

## Step 2: Update skill references with the agent-identity setup
**Goal**: Tell the agent to record its own identity once per repo.
**Implementation Logic**:
Add a short "Commit authorship" note to `references/git-discipline.md` (near §3; reaffirm `committing-changes` compatibility in §6). Add a one-time setup incantation to `references/wkas-patterns.md` — on first wake, if `wkas.agent.email` is unset, run `git config wkas.agent.name "<model/agent>"` / `git config wkas.agent.email "<addr>"` (Claude → `noreply@anthropic.com`; other endpoints supply their own) — and add a pointer from `references/cycle-protocol.md`.
**Deliverables**: `references/git-discipline.md` (authorship note), `references/wkas-patterns.md` (setup incantation), `references/cycle-protocol.md` (pointer)
**Consistency Checks**: `grep -rq 'wkas.agent' references/` (expected: PASS)
**Commit**: `docs(wkas-commit-identity): add agent-identity setup to skill references`
