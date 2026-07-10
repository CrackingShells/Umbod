# `umbod questions` read-side filtering is exact-match and status is a lossy bool pair — Observation (v0)

Date: 2026-07-10

---
type: observation
topic: umbod-cli
spotted-during: PI audit of daily `umbod questions` usage friction, requested by the user as a dedicated read-only investigation (not tied to an active code change)
date: 2026-07-10
domain: code
confidence: confirmed
urgency: low
deferred-because: Read-only investigation session; user asked for observation reports to cold-start a fresh engineering thread rather than an in-thread fix.
---

## What Was Noticed

The PI wants `umbod questions --topic` / `--id` to act as **pattern filters** (regex or simple glob) instead of exact-match, and wants the `--open`/`--answered` pair consolidated under a single `--status` argument on the theory that it already maps to an enum. Investigation confirms and refines both:

- `--topic` is exact-string match only; there is **no** read-side `--id` filter at all today (`--id` exists only as part of write mode and requires `--answer`).
- `--open`/`--answered` do **not** map to a question-level status enum — `Question` has no status field; openness is derived from `answer: Option<String>`. The only status-shaped enum is a private table-rendering helper, `StatusFilter { OpenOnly, AnsweredOnly, Both }`, and `Both` is already unreachable from the CLI (`(true, true)` is blocked by `clap`'s `conflicts_with`).
- Combining `--topic` with `--open`/`--answered` **already works** today — the "feels complicated to combine" friction is not a topic/status interaction bug. The actual gap is narrower: there is no way to request **both** statuses at once for a topic (no "all statuses" flag reaches `StatusFilter::Both`, even though that variant already exists in code with a comment anticipating exactly this future use).

## Context

User provided three numbered observations from daily driving of the `umbod` CLI in this session; this report covers the read-side half of observation (1). A parallel Explore agent traced the read path end-to-end (`src/cli.rs` argument definitions → `src/commands/shared/questions.rs` filtering/dispatch → `src/questions.rs` data model) and cross-checked against `tests/cmd_questions.rs`.

## Location Map

- `skills/umbod/scripts/umbod/src/cli.rs:372-411` — `Command::Questions` variant; full flag set (`all`, `topic`, `open`, `answered`, `full`, plus write-mode `id`/`answer`/`overwrite`/`append`). `long_about` at `cli.rs:357-370` explicitly separates read-mode flags from write-mode flags — `--id` is documented only under "Write mode."
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:14-32` — module header explaining digest-mode vs. filtered-table dispatch.
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:733` — `digest_mode = !all && topic_filter.is_none() && !open && !answered && !full` (bare-invocation dispatch).
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:763-767` — topic filter, exact `==` on slug:
  ```rust
  if let Some(slug) = topic_filter {
      if topic.slug != slug { continue; }
  }
  ```
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:779-783` — status filter applied after topic filter (confirms the two already compose).
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:880-901` — `StatusFilter` enum (`OpenOnly`, `AnsweredOnly`, `Both`) with a comment noting `Both` is "currently rejected by clap, but the variant exists so a future 'no filter' mode can be wired without churn."
- `skills/umbod/scripts/umbod/src/commands/shared/questions.rs:904-915` — `resolve_status_filter(open, answered)` — the match arm that makes `(true, true)` (`Both`) structurally unreachable via CLI.
- `skills/umbod/scripts/umbod/src/questions.rs:116-140` — `Question` struct (no status field) and `is_open()` (`self.answer.is_none()`).
- `skills/umbod/scripts/umbod/src/questions.rs:71-78` — `QuestionPriority { Hard, Soft }` — a separate axis (gates topic FSM), not a status; do not conflate with `--open`/`--answered`.
- `skills/umbod/scripts/umbod/src/questions.rs:717-723` — write-mode ID lookup, exact match: `questions.iter().find(|q| q.id == canonical_id)`.
- `skills/umbod/scripts/umbod/tests/cmd_questions.rs:190-200` — `cmd_questions_topic_filter_restricts_listing`, exercises `--topic` alone (default open) as existing coverage of the composition that already works.

## Evidence

- `cli.rs:374`: `#[arg(long)] topic: Option<String>` — no regex/glob crate imported or referenced anywhere in `questions.rs`, `topics.rs`, or `questions_parser.rs` (confirmed via search).
- `cli.rs:391-394`: `id: Option<String>` is annotated `#[arg(long, requires = "answer")]` — clap will reject `umbod questions --id Q-005` with no `--answer` present, so there is no "look up one question by ID" read path today.
- `cli.rs:373` / `cli.rs:376`: `#[arg(long, conflicts_with = "topic")] all: bool` and `#[arg(long, conflicts_with = "answered")] open: bool` — `topic` only conflicts with `all`, not with `open`/`answered`, confirming the two already compose at the parser level.

## Hand-off Questions

<!-- Working theory: this is a feature request, not a bug. Two independent, separable improvements are being conflated by the user's phrasing ("consolidate under `--status`") but the code shows they need different treatment. -->
- Should `--topic`/`--id` gain pattern matching (regex via the `regex` crate, or a simpler glob/substring match)? If so, decide: substring-contains (cheapest, matches "search for a topic name pattern" framing), shell-glob (`*`/`?`), or full regex — each has a different false-positive risk on topic slugs and question IDs.
- Should a read-side `--id` filter be added independently of write mode (currently `--id` is write-only via `requires = "answer"`)? This looks like a distinct, currently-missing capability, not solvable by pattern-matching alone.
- Should `--open`/`--answered` be replaced by a single `--status <open|answered|all>` arg (a real enum, not the current two independent booleans), reusing the existing `StatusFilter` variants (`OpenOnly`/`AnsweredOnly`/`Both`) which already anticipate an "all" mode in a code comment? This is a clap-surface change only — `StatusFilter` and its resolution already exist; only the CLI arg shape and `resolve_status_filter`'s signature need to change.
- Is there a reason `Both` was deliberately left unreachable rather than exposed as `--all` or `--status all` at the time it was written? Check git blame / the design-plan reference this module presumably follows (`commands/shared/questions.rs` module header references a design plan for the answer-mode policy — check whether the same plan discusses status filtering).

## Scope Boundary

This report authorizes investigation and design of read-side filtering changes to `umbod questions` only. It does not authorize touching write-mode semantics (`--overwrite`/`--append`/answer completion messaging — see the companion report `01-questions_write_crud_and_messaging_v0.md`) or the PI-branch guard (see `01-pi_branch_auto_checkout_v0.md`).
