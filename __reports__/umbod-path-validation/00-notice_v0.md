# umbod Path Validation — Notice (v0)

Date: 2026-08-26

---
type: notice
title: Align path validation across project-API commands
tag: gap
effort: S
reversibility: easy (additive validation, revertible)
evidence: verified
spotted-during: v0.9.0 project-API release wrap-up Q&A on path handling
date: 2026-08-26
status: open
---

## TL;DR
- `project --add`/`--reassign` silently accept non-existent paths; `discover` validates but they don't.
- Surface now: registry is brand-new (v0.9.0), no users depend on the lax behavior yet.
- Primary cost: strict validation blocks registering a not-yet-created or unmounted project path.

## Context
Cheapest moment to tighten is now — before the register-now/fail-later habit sets a precedent users script around. The fix is additive and small; the only real decision is resolution-time behavior for the global flags.

## Scope Delta
- `project --add`/`--reassign` (via `config::add`/`reassign` or the `project` handler): **absolutize-then-validate** — after `absolutize_if_relative`, check the path exists and is a directory, returning a typed `UmbodError` (the existing `E_ARGUMENT`/`E_NOTFOUND` idiom) instead of storing a bogus path. Relative paths must keep working (validate *after* absolutization, never instead of it).
- Optional stricter tier: warn (or error) when the path exists but lacks `__threads__/`, reusing `topics::is_umbod_project`.
- Decide once, apply consistently: `--directory <missing>` and `--project <stale path>` currently **fail-later** downstream ("`__threads__/` not found under X"). Either keep that (matches today's bare-cwd behavior) or move to fail-fast at `resolve_project_root` with the same typed error — but don't leave the surface split.
- Tests: extend `cmd_project` (add/reassign reject a non-existent path, still accept a valid relative one); add a resolution test only if fail-fast is chosen.
- Reference: `discover.rs:297` already models the desired "does not exist or is not a directory" error to mirror.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | One consistent path-error idiom; typos caught at write time, not much later at first use. | Keeps `--add` usable to pre-register a path that doesn't exist yet (unmounted volume, about-to-clone repo). |
| **Cost** | Loses pre-registration of not-yet-existing paths unless an explicit `--force`/`--allow-missing` escape hatch is added. | The register-now/fail-later asymmetry persists; a typo'd `--add` stays silent until `--project` is used. |

## If Accepted — Next Step
Open a small dedicated thread (roadmap patch or single leaf) to add absolutize-then-validate to `project --add`/`--reassign`, decide the `--directory`/`--project` resolution policy, and cover both with tests.

## If Declined — Next Step
Archive this notice; document the lax "register-now, validated-on-use" behavior explicitly in `docs/cli.md` §Projects so it reads as intentional rather than an oversight.
