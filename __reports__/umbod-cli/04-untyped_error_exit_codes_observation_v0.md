# Untyped anyhow! error sites causing wrong exit codes — Observation (v0)

Date: 2026-08-26

---
type: observation
topic: umbod-cli
spotted-during: exhaustive multi-agent sweep dispatched after the v0.9.1 patch campaign fixed two instances of this exact bug shape (reopen's --confirm refusal, and pause/resume/close/reopen's missing-topic case) and the user asked for a full accounting of how many more exist
date: 2026-08-26
domain: code
confidence: confirmed
urgency: medium
resolution: resolved in v0.9.2 (campaign __roadmap__/umbod-v0-9-2-exit-codes) — see the corrections note below
deferred-because: full fix is a 36-site, ~12-file effort — far larger than the v0.9.1 patch campaign that surfaced the pattern; needs its own dedicated triage and roadmap, not an inline fix
---

## What Was Noticed

`umbod`'s exit-code contract is `main.rs`'s `format_error`, which walks the `anyhow::Error` chain looking for a `downcast_ref::<UmbodError>()`; anything not carrying a concrete `UmbodError` falls through to the generic `E_INTERNAL`/exit-15 default. Across the crate, **36 call sites** raise an error this way instead of constructing the typed `UmbodError` variant `docs/cli.md` already documents for that scenario — so the documented `E_REFUSED`/`E_NOTFOUND`/`E_ARGUMENT` never actually fires; the CLI silently returns 15 instead.

This is the identical bug shape fixed three times already this session (`reopen.rs:62`, `state_change.rs:63`, and `state_change.rs`'s `parse_status` call) — a bare `anyhow!(...)` or a `.with_context(...)`-wrapped raw error with no `UmbodError` anywhere in the chain.

## Context

Primary task at the time: the user asked for "a proper scan or review with your agents about these types of bugs" after two follow-up task chips (spawned individually, one at a time) started feeling like a drip-feed. Three agents swept in parallel — a grep-based inventory of every bare `anyhow!` call site, a semantic sweep for resource-loading gaps beyond the `anyhow!` macro pattern (raw `?`-propagated errors, `.with_context()` wraps), and a live build-and-probe cross-check of every `docs/cli.md` Exit-codes claim against the real binary. Deliberately NOT fixed inline — the scope (36 sites, 12 files) is a full campaign's worth of work, not something to smuggle into a "report back" turn.

## Location Map

**13 sites → should be `UmbodError::Refused` (exit 7):**
- `src/commands/llm/begin_cycle.rs:242` — orphan cycle without `--resume`/`--abort-prior`
- `src/commands/llm/begin_cycle.rs:335` — FSM: cannot consume pi-reviewed
- `src/commands/llm/finish_cycle.rs:200` — `--outcome escalated` requires `--escalation-reason`
- `src/commands/llm/finish_cycle.rs:922` — per-topic lock contention
- `src/commands/pi/init.rs:131` — slug already exists
- `src/commands/pi/init.rs:157` — branch already exists
- `src/commands/pi/init.rs:171` — refusing to overwrite pre-commit hook
- `src/commands/pi/init.rs:246` — uncommitted tracked changes block init
- `src/commands/pi/priority.rs:83` — priority change on closed topic
- `src/commands/pi/ack.rs:153` — ack refused, topic closed
- `src/commands/pi/ack.rs:160` — ack refused, topic paused
- `src/commands/pi/ack.rs:185` — ack refused, FSM
- `src/commands/llm/abort_cycle.rs:96` — refusing to abort a tagged cycle

**20 sites → should be `UmbodError::NotFound` (exit 4):**
- Nine share one duplicated pattern — each module hand-rolls its own private `find_topic` doing `.ok_or_else(|| anyhow!("topic \`{slug}\` not found..."))`: `src/commands/llm/begin_cycle.rs:597`, `src/commands/llm/abort_cycle.rs:71`, `src/commands/llm/inbox_ack.rs:420`, `src/commands/llm/finish_cycle.rs:214`, `src/commands/llm/diff.rs:236`, `src/commands/shared/log.rs:241`, `src/commands/pi/show.rs:443`, `src/commands/pi/inbox.rs:130`, `src/commands/pi/repair.rs:191` (see companion notice on consolidating this helper).
- Five are `parse_status` calls with the identical missing-`STATUS.md` gap the `pause`/`resume`/`close`/`reopen` fix already closed, just in different files: `src/commands/llm/begin_cycle.rs:330`, `src/commands/pi/priority.rs:79`, `src/commands/pi/ack.rs:143`, `src/commands/llm/finish_cycle.rs:334`, `src/commands/llm/finish_cycle.rs:710`.
- `src/commands/shared/log.rs:282` — cycle not found
- `src/commands/llm/inbox_ack.rs:513` — inbox item id(s) not matched
- `src/commands/llm/finish_cycle.rs:233` — no cycle directory found (borderline: reads more like a workflow precondition than a lookup miss; `Refused` may fit better — flagged as a hand-off question)
- `src/commands/llm/diff.rs:171` — no prior cycle to default `--from` against (same borderline note as above)
- `src/git_ops.rs:528` — `find_reference` for a diff snapshot ref that doesn't exist; the only site found via raw `?` propagation with no `anyhow!` macro at all, so a plain grep for `anyhow!(` would miss it
- **Systemic gap**: `TopicsError` (produced by `enumerate_topics`, including `src/topics.rs:208`'s own `parse_status` call) has **no `UmbodError` mapping anywhere in the crate** — this is also why `umbod status` silently returns `E_INTERNAL` on a permission error mid-`__threads__/` walk, documented as `E_IO`/6.

**2 sites → should be `UmbodError::InvalidArgument` (exit 8):**
- `src/matcher.rs:82` (`validate_slug`) — called directly by `init.rs`, unlike `src/commands/project.rs` which wraps the same function in a correct `E_ARGUMENT` mapping
- `src/commands/llm/begin_cycle.rs:139` — `--resume`/`--abort-prior` mutual exclusion

**1 site, not yet localized to an exact line** — confirmed live (`umbod questions -t <topic>` against a malformed `QUESTIONS.md` returns `E_INTERNAL` where the doc promises `E_NOTFOUND`) but not pinned by either code sweep, since `ask`/`answer` already route the identical situation correctly through `src/commands/shared/mod.rs::map_questions_error` — `umbod questions`'s own read path evidently doesn't use that helper. Needs a quick look at `src/commands/pi/questions.rs` (or wherever `umbod questions` is implemented) before fixing.

## Evidence

- Live capture: `umbod close nonexistent-topic` on a project with `__threads__/` present but no such topic → `error[E_INTERNAL]: ...` exit 15 (pre-this-session's `state_change.rs` fix pattern, same shape at the 20 NotFound sites above).
- Live capture: `umbod priority nonexistent-topic high` → `error[E_INTERNAL]: failed to read STATUS for topic \`nonexistent-topic\`: I/O error on .../STATUS.md: No such file or directory ...`, exit 15 — `docs/cli.md` documents `4 (E_NOTFOUND)` for this exact case.
- `docs/cli.md` cross-reference: of the 33 Refused/NotFound findings (13 + 20), the live behavioral sweep confirmed the documentation already promises the correct typed code at essentially every one of these sites — these are not speculative classifications, they're broken promises the docs already state.
- Three independent search angles (grep-for-`anyhow!`, semantic resource-loading sweep, live binary probing) converged on the same 36-site inventory with no contradictions, cross-validating the count.

## Hand-off Questions

Working theory: the exact fix pattern is already established and proven three times this session — inspect the concrete error type before wrapping it in `.with_context()`, construct the matching `UmbodError` variant when the failure mode is "the thing doesn't exist" / "policy says no" / "argument is malformed," and leave every other failure mode on the existing bare-anyhow/`E_INTERNAL` path. No new abstraction is needed for the 27 non-duplicated sites; the 9 `find_topic` sites are a separate consolidation decision (see companion notice).

- Fix all 36 in one campaign, or split by command family (`llm/*` vs `pi/*` vs shared)?
- Consolidate the 9 duplicated `find_topic` copies first (as a foundational leaf, mirroring how this session's `paths.rs` helper was landed before its 3 consumers), or fix each of the 9 inline and accept the duplication persisting?
- For the two borderline sites (`diff.rs:171`, `finish_cycle.rs:233`) — `Refused` or `NotFound`? Both currently read as "no prior/no cycle exists, do X first," closer in spirit to a workflow precondition than a slug that doesn't resolve.
- Does the systemic `TopicsError`→`UmbodError` gap warrant its own `From` impl (covering `status`, and any other consumer of `enumerate_topics`), or should each call site keep mapping it locally per this crate's established anti-blanket-`From` convention (see `TopicMatchError`'s two independent mappings in `ask.rs`/`answer.rs`)?
- Is `umbod questions`'s read path missing `map_questions_error` an oversight, or does that command intentionally handle `QuestionsError` differently from `ask`/`answer`? Needs source inspection before assuming it's the same fix.

## Scope Boundary

This report does not authorize touching `docs/cli.md`'s generated Examples blocks directly (must go through `regen_docs --write`), nor does it authorize fixing the 13 separate doc-accuracy findings covered in the companion notice `04-docs_exit_code_accuracy_notice_v0.md` — those are documentation corrections, not the same code-fix shape, and mixing the two would blur triage.

## Corrections (added 2026-08-27, at campaign close)

This inventory was load-bearing for the whole v0.9.2 campaign and it was wrong in BOTH
directions. Recorded here so the next campaign does not inherit the same premises.

**Counted sites that cannot fire (4).** Two of the thirteen `Refused` sites are unreachable
branches: `begin_cycle.rs`'s and `ack.rs`'s FSM refusals are each gated on a state whose only
FSM edge is unconditional (`(PiReviewed, CycleStarted) => Active` and
`(NeedsPiReview, PiAck) => PiReviewed`), so `can_transition` can never return `Err` there.
Both were typed defensively because the `Result` must be handled, but no test can drive them.
Separately, `finish_cycle.rs`'s two `parse_status` sites are unreachable in practice:
`enumerate_topics` runs first in every invocation and already parses the same path, and
nothing between touches it.

**Missed real sites (3).** `begin_cycle.rs`'s `write_status` call had the identical bug shape
as the `parse_status` site beside it. `inbox_ack.rs`'s "repository has no workdir" guard was a
`Refused` site never listed. `show.rs`'s `parse_questions` call fell through to `E_INTERNAL`
for a malformed QUESTIONS.md.

**Scoped a systemic gap too narrowly.** The `TopicsError` finding was framed as affecting
`umbod status`; in fact all 14 `enumerate_topics` callers discarded the typed error with a
byte-identical context string.

**One classification question answered.** The report asked whether `umbod questions` missing
`map_questions_error` was an oversight or intentional. It was an oversight: `ask.rs` and
`answer.rs` route the identical error through that helper and no divergent rationale exists
anywhere in the codebase.

The two borderline sites the report flagged (`diff.rs`'s no-prior-cycle,
`finish_cycle.rs`'s no-cycle-directory) needed no judgement call: `docs/cli.md` already
documented both as `E_NOTFOUND`.
