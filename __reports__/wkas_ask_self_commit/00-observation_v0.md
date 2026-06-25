# wkas ask — uncommitted QUESTIONS.md causes L3 gate failures — Observation (v0)

Date: 2026-06-17

---
type: observation
topic: wkas_ask_self_commit
spotted-during: post-mortem review of a wkas agent cycle complaint (L3 gate tripping on QUESTIONS.md)
date: 2026-06-17
domain: code
confidence: confirmed
urgency: medium
deferred-because: design decision (batch UX, CommitType taxonomy) belongs to the engineering team, not the reviewing agent
---

## What Was Noticed

`wkas ask` is the only structural LLM command that writes a tracked file without committing it.
Every peer command — `begin-cycle`, `finish-cycle`, `inbox-ack` — owns its commit.
`ask` appends to `QUESTIONS.md` atomically (temp + rename) and exits, leaving the file modified but untracked in git.
The `finish-cycle` L3 gate refuses (`E_REFUSED`, exit 7) on **any** uncommitted non-gitignored file with no prefix exemption, so any cycle where `wkas ask` was called and the agent forgot the follow-up manual commit will fail at `finish-cycle`.
This has been observed in the field: an agent committed `QUESTIONS.md` manually under `chore(restart): record steering questions` to unblock a cycle.

## Context

Spotted while evaluating whether an agent's complaint ("wkas ask left QUESTIONS.md uncommitted, tripping the finish-cycle L3 gate") reflected a CLI bug or an agent error.
Conclusion: the CLI is behaving as designed; the agent failed to follow the honesty-contract §2 rule ("files produced are committed").
The root cause is structural, not a one-off agent mistake: frontier models can miss the follow-up commit step reliably enough that this will recur.
The observation was not addressed in-thread because the fix involves three interlocked decisions (helper promotion, commit-type taxonomy, and batch UX) that the engineering team should own.

## Location Map

```
skills/working-async/scripts/wkas/src/commands/llm/ask.rs
    run_ask() — no git operations; exits after append_question + stdout

skills/working-async/scripts/wkas/src/commands/llm/inbox_ack.rs
    commit_inbox_ack()            — established scratch-index commit pattern
    overlay_path_into_scratch()   — shared helper (currently private to this file)

skills/working-async/scripts/wkas/src/commands/pi/ack.rs
    commit_pending_pi_edits()     — second copy of the same scratch-index pattern
    (overlay helper duplicated here; not yet promoted to git_ops.rs)

skills/working-async/scripts/wkas/src/git_ops.rs
    — natural home for the shared overlay helper (branch/tag/hook ops already here)

skills/working-async/scripts/wkas/src/commits.rs
    CommitType enum               — PiAck variant exists; no LlmAsk equivalent yet
    format_message()              — builds "type(scope): summary"

skills/working-async/scripts/wkas/tests/commit_format.rs
    — audit test that walks git log and asserts all wkas-authored commits
      conform to the expected regex; must be updated if CommitType gains a variant

skills/working-async/references/honesty-contract.md  §2, §5
    — traceability rule; L3 gate rationale

skills/working-async/references/wkas-patterns.md  §4
    — L3 gate: "refuses on any uncommitted, non-gitignored file; no prefix exemption"
```

## Evidence

**1. `ask.rs` has zero git operations.**
`run_ask` calls `append_question` (atomic file write), prints the minted Q-ID, and returns `Ok(())`.
No `Repository::open`, no `git2::Index`, no `repo.commit`.

**2. The scratch-index pattern is already the standard for structural commits.**
`commit_inbox_ack` in `inbox_ack.rs` does the following, and `commit_pending_pi_edits` in `pi/ack.rs` mirrors it:

```
scratch = git2::Index::new()           // fresh index, no workdir association
scratch.read_tree(HEAD tree)           // seed from HEAD — preserves all other files
overlay_path_into_scratch(repo, scratch, rel_path, abs_path)
    // repo.blob(bytes) → blob OID
    // IndexEntry { mode: 0o100_644, id: blob_oid, path: rel_path, ... }
    // scratch.add(entry)
tree_oid = scratch.write_tree_to(repo)
repo.commit(Some("HEAD"), sig, sig, message, tree, parents)
// post-commit: refresh on-disk index for the committed paths
//   so repo.statuses() doesn't flag them as INDEX_DELETED
```

The on-disk index is **never read for the commit tree** and is only touched *after* the commit lands (to update it to the new HEAD).
This means the commit is safe to issue mid-cycle without disturbing any files the agent has staged.

**3. `overlay_path_into_scratch` is duplicated.**
The helper exists privately in both `inbox_ack.rs` and `pi/ack.rs` — two copies of the same function, currently not shared through `git_ops.rs`.
Adding a third caller in `ask.rs` without first promoting the helper would make three independent copies.

**4. `CommitType::PiAck` (`pi-ack`) precedent.**
From `commits.rs`:
```rust
/// Produced exclusively by `wkas ack <topic>` when committing
/// pending edits to the four PI-mailbox files (STATUS, INTENT,
/// INBOX, QUESTIONS). Lets downstream tooling find PI-authored
/// commits trivially via `git log --grep '^pi-ack'`. This variant
/// is not part of the standard Conventional Commits taxonomy and
/// is intentionally absent from the `committing-changes` skill's
/// commitlint config.
PiAck,
```
The rationale is searchability: a distinct prefix makes wkas-structural commits trivially grep-able, separate from agent-authored `chore` commits.
The same rationale applies symmetrically to LLM-ask commits.

**5. L3 gate is absolute.**
From `wkas-patterns.md §4`:
> `wkas finish-cycle` refuses (`E_REFUSED`, exit 7) on any uncommitted, non-gitignored file: **there is no prefix exemption**.

QUESTIONS.md is tracked; it will always trip the gate if uncommitted.

## Hand-off Questions

Working theory: the fix has three parts, each with a decision the engineering team owns.

---

**Part 1 — Promote the shared helper (prerequisite)**

Move `overlay_path_into_scratch` from `inbox_ack.rs` to `git_ops.rs` as a `pub(crate)` function.
Update `inbox_ack.rs` and `pi/ack.rs` to call the shared version.
This deduplicates an existing latent drift risk before adding a third caller.

*Decision for engineers*: Is this promoted as a standalone cleanup PR, or bundled with Part 3?
The helper is self-contained; a standalone PR is easier to review but adds a merge step.

---

**Part 2 — Commit-type taxonomy**

Option A — Add `CommitType::LlmAsk` (`llm-ask`):
- Mirrors `PiAck` exactly; makes LLM-ask commits grep-able (`git log --grep '^llm-ask'`)
- Requires updating `commit_format.rs` audit test and, if the `committing-changes` skill's commitlint config lists allowed types, that config too
- Makes the PI↔LLM asymmetry structurally visible in commit history

Option B — Reuse `CommitType::Chore`:
- No taxonomy change, no audit-test update
- LLM-ask commits are not distinguishable from other `chore` commits without reading the summary
- Lower cost, weaker searchability

*Decision for engineers*: which option, and if A, what is the commitlint config update scope?

---

**Part 3 — `wkas ask` self-commit with optional batching**

Proposed signature change:

```
# current
wkas ask <topic> "<question>"  [--hard]

# proposed
wkas ask <topic> "<question>" ["<question2>" ...]  [--hard]
```

Behaviour:
1. Mint all Q-IDs in sequence via `append_question` (current atomicity guarantee preserved)
2. Build one scratch-index commit covering the single QUESTIONS.md mutation
3. Commit message: `llm-ask(<slug>): record N steering question(s) (Q-001, Q-002, …)` (or `chore` if Option B above)
4. Return all minted IDs in the JSON output (`q_ids: ["Q-001", "Q-002"]`)

Rationale for batching: questions identified in one reasoning pass belong to the same "ask" event.
N individual calls would produce N commits for one act of asking; a single batched call produces one commit.
The atomicity property also improves: the PI sees all questions from a given pass at once, or none.

*Decision for engineers*: accept variadic form, or keep single-question-only and rely on repeated calls?
If variadic: the JSON output field changes from `q_id: string` to `q_ids: string[]` — a breaking change for any tooling already consuming `wkas ask --json`.

---

**Cross-cutting question**

`wkas ask` is currently callable outside a cycle (pre-cycle ask is documented as legitimate).
In that case there is no `begin-cycle` commit to serve as the parent — the scratch-index commit would land directly on the branch tip, which is fine.
Engineers should confirm this edge case is covered by the proposed integration tests.

## Scope Boundary

This report does not authorize changes to `finish-cycle`, the L3 gate logic, the honesty contract, or any PI-facing commands; changes are limited to `ask.rs`, the `overlay_path_into_scratch` helper, `commits.rs`, and their associated tests.
