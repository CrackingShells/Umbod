# Consolidate the duplicated find_topic helper — Notice (v0)

Date: 2026-08-26

---
type: notice
title: Consolidate duplicated find_topic lookup helper
tag: improvement
effort: S
reversibility: easy (additive extraction, revertible)
evidence: verified
spotted-during: exhaustive sweep for untyped-error exit-code bugs (companion observation 04-untyped_error_exit_codes_observation_v0.md)
date: 2026-08-26
status: accepted — resolved in v0.9.2
---

## TL;DR
- Nine command modules each hand-roll their own `find_topic`, all with the identical bare-`anyhow!` bug.
- All nine need the exact same `UmbodError::NotFound` fix — one shared helper avoids nine near-identical edits.
- Wording/signature diverges slightly per module, so consolidation isn't a pure mechanical extraction.

## Context
Discovered as a side effect of inventorying the 36 untyped-error sites: 9 of the 20 `NotFound`-shaped ones are the same "topic slug not found under `__threads__/`" lookup, copy-pasted per file rather than shared. Fixing the bug 9 times independently would re-accrete the exact duplication this session's `paths.rs` consolidation (for the unrelated absolutize/path-validation fix) was designed to avoid.

## Scope Delta
- New shared helper (e.g. `topics::find_topic(topics: &[Topic], slug: &str) -> Result<&Topic, UmbodError>`, or similar — exact placement TBD) replacing 9 private copies
- Touches: `begin_cycle.rs`, `abort_cycle.rs`, `inbox_ack.rs`, `finish_cycle.rs`, `diff.rs`, `log.rs`, `show.rs`, `inbox.rs`, `repair.rs`
- Should land as the first leaf of any exit-code-fix campaign, before the 9 call sites are patched individually — mirrors how `paths.rs` preceded its 3 consumers this session

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | One lookup, one `NotFound` message format, one place to fix if the "not found" wording ever needs to change again | Zero design risk — no new shared abstraction to get wrong across 9 call sites with slightly different surrounding context |
| **Cost** | Small design decision needed (signature, module placement, message wording) before any of the 9 fixes can start | Duplication persists; a future wording/behavior change means re-touching 9 files again |

## If Accepted — Next Step
Author this as the foundational leaf of the exit-code-fix campaign (or roadmap), landed and merged before the 9 dependent call-site fixes are dispatched.

## If Declined — Next Step
Fix each of the 9 `find_topic` call sites inline with its own local `UmbodError::NotFound` construction, as part of the broader exit-code-fix effort; duplication persists but no new module is introduced.
