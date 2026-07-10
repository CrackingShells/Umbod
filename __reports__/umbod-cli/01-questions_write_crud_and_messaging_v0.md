# `umbod questions` write mode has no delete, and its completion message is always the same wrong string — Observation (v0)

Date: 2026-07-10

---
type: observation
topic: umbod-cli
spotted-during: PI audit of daily `umbod questions` usage friction, requested by the user as a dedicated read-only investigation (not tied to an active code change)
date: 2026-07-10
domain: code
confidence: confirmed
urgency: medium
deferred-because: Read-only investigation session; user asked for observation reports to cold-start a fresh engineering thread rather than an in-thread fix.
---

## What Was Noticed

Two related write-side gaps in `umbod questions`, both confirmed against source:

1. **No delete/remove capability exists** for a question or an answer. `AnswerMode` is a closed 3-variant enum (`FillOpen`/`Overwrite`/`Append`) with an explicit "EXHAUSTIVE — adding a fourth mode would be a deliberate UX change" comment. There is no `remove_question()` counterpart to `append_question()`.
2. **The post-write completion message is a single hardcoded string, always `"<id> answered (open → answered)"`, regardless of which of the three write flags actually ran.** For `--overwrite` or `--append` on an already-answered question, this message is factually wrong — the question was not "open" beforehand, and the message never says "overwritten" or "appended." The `answer_mode` value needed to distinguish these cases is computed and in scope right where the message is built, but is never read when constructing it.

## Context

User provided three numbered observations from daily driving of the `umbod` CLI in this session; this report covers the write-side half of observation (1) (missing CRUD delete arm, and the inaccurate completion printout the user specifically flagged: "the only thing the completion statement says is that the question switched from open to answered, but this is inaccurate"). A parallel Explore agent traced the full write path (`src/cli.rs` → `src/commands/shared/questions.rs::run_questions_to` → `src/questions.rs::set_answer` → `src/ux/json.rs::render_summary`) and cross-checked against `tests/cmd_questions.rs`.

## Location Map

- `skills/umbod/scripts/umbod/src/cli.rs:391-411` — write-mode flags: `id` (requires `answer`), `answer` (requires `topic`+`id`), `overwrite`/`append` (mutually `conflicts_with`).
- `skills/umbod/scripts/umbod/src/questions.rs:159-170` — `AnswerMode` enum + "EXHAUSTIVE" closed-design comment (lines 159-161).
- `skills/umbod/scripts/umbod/src/questions.rs:704-868` — `set_answer()`, the single function all three write flags route through; returns `QuestionsResult<()>` only — does not report which mode ran or the prior open/answered state back to the caller.
- `skills/umbod/scripts/umbod/src/questions.rs:734-739` — `AlreadyAnswered` refusal for bare `--answer` (no modifier) on an already-answered question.
- `skills/umbod/scripts/umbod/src/questions.rs:813-822` — overwrite: replaces answer line, deletes continuation body lines.
- `skills/umbod/scripts/umbod/src/questions.rs:823-831` — append: keeps existing answer + continuation lines, inserts new signed body after.
- `skills/umbod/scripts/umbod/src/questions.rs:220-239` — `QuestionsError` variants (no delete-related variant).
- `skills/umbod/scripts/umbod/src/questions.rs:596-664` — `append_question()` (question **creation**, used by the separate `umbod ask` command) — the only other mutating entry point; no deletion counterpart anywhere in the file.
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:636` — `run_questions_to`'s single write-mode branch (`if let Some(answer_text) = answer`) — the one place a new top-level "delete" arm would need to be added (not just a new `AnswerMode` variant, since deletion isn't an answer-mode operation).
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:681-722` — completion-message construction, immediately after `set_answer()` succeeds; `answer_mode` is computed at 681-688 but not referenced again below line 688.
- `skills/umbod/scripts/umbod/src/ux/json.rs:140-143,156-208` — `render_summary` / `SummaryArgs`, including an existing typed `transition: Option<(...)>` mechanism (used by `pause`/`resume`/`priority` per the doc comment at `json.rs:206-208`) that the questions write path passes as `None` instead of using.
- `skills/umbod/scripts/umbod/tests/cmd_questions.rs:743-774` — `cmd_questions_overwrite_append_conflict`, confirms `--overwrite`/`--append` are mutually exclusive at the clap layer (exit code 2).

## Evidence

Verbatim completion-message construction, `commands/shared/questions.rs:701-708` (paraphrased structure, exact per investigation):
```rust
let details_human = format!("{q_id} answered (open → answered)");
...
"transition": "open → answered",
```
This literal string is emitted unconditionally after any successful `set_answer()` call — for `FillOpen` (correct), `Overwrite` (wrong: the question was already answered, not open), and `Append` (wrong: same reason).

Rendered human-mode output example: `▏ questions topic alpha Q-001: Q-001 answered (open → answered)` — printed identically whether the PI just answered a fresh question, overwrote an existing answer, or appended a note to one.

## Hand-off Questions

<!-- Working theory: fixing the message is a small, mechanical, low-risk change (the data needed is already in scope or one cheap read away); adding delete is a deliberate design decision the "EXHAUSTIVE" comment explicitly flags as such — it should not be added reflexively. -->
- For the message fix: should `set_answer()` be changed to return a small struct (e.g. `{ was_open: bool }`) so the caller can branch on `(answer_mode, was_open)`, or should `run_questions_to` instead call `parse_questions` itself before `set_answer` to capture `target_q.is_open()` directly? The former avoids a duplicate parse; the latter avoids changing `set_answer`'s signature. Which is preferred depends on how many other call sites depend on `set_answer`'s current return type — worth checking before choosing.
- What should the three distinct messages say? E.g. `"answered (open → answered)"` / `"answer overwritten (answered → answered)"` / `"appended to existing answer"` — should these reuse `render_summary`'s existing typed `transition` mechanism (already used by `pause`/`resume`/`priority`) instead of hand-building `details_human` strings, for consistency with those other commands?
- Should a delete/remove capability be added at all, and if so, what does it delete — the whole question (including the prompt text), or just the answer (reverting to open)? The "EXHAUSTIVE" comment on `AnswerMode` at `questions.rs:159-161` references "the design plan's §'Re-answer policy'" — that design plan should be located and consulted before adding a fourth mode, since the comment implies this was a considered, not accidental, omission.
- If delete is added, does it need its own `QuestionsError` variant(s), and should it live as a new top-level branch in `run_questions_to` (per the investigation, `AnswerMode` is not the right enum to extend for this, since deletion is not an answer-mode operation)?

## Scope Boundary

This report authorizes investigation and design of write-mode CRUD completeness and completion-message accuracy for `umbod questions` only. It does not authorize touching read-side filtering (see the companion report `01-questions_read_filtering_v0.md`) or the PI-branch guard (see `01-pi_branch_auto_checkout_v0.md`).
