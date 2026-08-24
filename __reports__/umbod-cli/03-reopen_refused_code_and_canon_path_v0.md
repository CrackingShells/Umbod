# `reopen` refusal exit-code + stale canon path — Observation (v0)

Date: 2026-08-25

---
type: observation
topic: umbod-cli
spotted-during: regenerating docs/cli.md examples from the real binary (round-02 notice fix)
date: 2026-08-25
domain: code
confidence: confirmed
urgency: low
deferred-because: doc-regen task was examples-only; both fixes touch code/comments outside that scope
---

## What Was Noticed

Two independent contract-vs-reality gaps surfaced while driving the real `umbod`
binary to regenerate `docs/cli.md`:

- **A. `reopen` refusal returns the wrong error code.** `umbod reopen <topic>`
  without `--confirm` exits `15` (`E_INTERNAL`), but the `reopen` section's own
  **Exit codes** table documents `7` (`E_REFUSED`) for a missing required flag.
  The regenerated example captured `▏ error[E_INTERNAL]: umbod reopen requires
  --confirm`, which is why the reopen refusal example was dropped from the doc
  rather than shipped (it would contradict the table two paragraphs above it).
- **B. One stale canon path in a module doc-comment.** `src/ux/render/human.rs:6`
  cites `__canons__/umbod-output-ux/...`; the directory is `wkas-output-ux/`
  (five other src files use the correct spelling). Pre-existing wkas→umbod rename
  drift, unrelated to this session's edits.

Note on attribution: an implementer subagent reported B at `status.rs:460` and
lumped A as "reopen/close". Both were wrong — B is at `human.rs:6` (nothing in
`status.rs`), and `close` has no `--confirm` flag at all, so A is `reopen`-only.
Corrected here after direct source inspection.

## Context

Primary task (this session): fix the round-02 notice — regenerate every
`docs/cli.md` **Examples** block from real captured output and add a standing
guard. That task was scoped to the examples blocks only. A is a genuine
error-mapping bug (behaviour + exit code, with test implications); B is a
one-word comment typo. Both were left untouched to keep the doc-regen change
reviewable and single-purpose.

## Location Map

- `src/commands/pi/reopen.rs:62` — `return Err(anyhow!("umbod reopen requires --confirm"));` (the bare `anyhow!` → `E_INTERNAL`)
- `docs/cli.md` — `### umbod reopen` section, its **Exit codes** table (documents `7`/`E_REFUSED`) vs. the (currently omitted) refusal example
- `src/ux/render/human.rs:6` — `//! (__canons__/umbod-output-ux/...)` — should be `wkas-output-ux`
- Correct spelling precedent: `src/ux/render/doc.rs:31`, `src/ux/json.rs:152`, `src/ux/text.rs:5`, `src/commands/llm/inbox_ack.rs:334`, `src/commands/pi/show.rs:290`
- Error-variant reference: the crate's `UmbodError::Refused` (the intended mapping for A)

## Evidence

- A — captured verbatim from the real binary during regen: `▏ error[E_INTERNAL]: umbod reopen requires --confirm` (exit 15). Contrast `answer`'s ambiguous-topic refusal, which correctly emits `▏ error[E_REFUSED]: …` (exit 7) and IS coherent with its table.
- A — source: `reopen.rs:62` uses `anyhow!(...)` (maps to `E_INTERNAL`) where sibling refusals use `UmbodError::Refused`.
- B — `git show HEAD:…/human.rs` line 6 carries the `umbod-output-ux` string identically (pre-existing, not introduced this session); the `wkas-output-ux/` directory is what the other five references target.

## Re-observation Steps

- A: `cargo build --release && ./target/release/umbod reopen <any-topic>` (no `--confirm`) in a sandbox repo → observe exit 15 + `E_INTERNAL`.
- B: read `src/ux/render/human.rs:6`.

## Hand-off Questions

Working theory: A is a one-line swap of `anyhow!(...)` → the `UmbodError::Refused`
variant (mirroring the `answer` ambiguous-topic path); B is a one-word comment
edit. The only real design question is whether fixing A should also restore the
refusal example to the `reopen` doc section (it becomes coherent once the code
returns `E_REFUSED`).

- For A: does any test currently assert the exit code / error kind of the `reopen` refusal? A fix must add or update one, or the drift recurs. Does the regen generator's `reopen` block need the refusal example added back once the code is correct?
- For A: are there OTHER `anyhow!`-based refusals across the command surface that should be `E_REFUSED`? (Worth a quick sweep — this may be one instance of a pattern.)
- For B: pure comment fix; any reason to batch it with a wider rename-drift sweep rather than fix in isolation?

## Scope Boundary

This report authorizes a fresh thread to fix A and/or B in their own change; it does not authorize touching the doc-regen generator, `docs/cli.md`'s example blocks, or the `help_smoke` guard delivered by the primary task.
