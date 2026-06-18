# working-async-setup

## Context
Campaign that delivers the `working-async-setup` skill (Track B) together with the `wkas` CLI hardening it depends on (Track A). The bootstrap of a `working-async` project has now been done twice (Hatchling, usd-bio) and the knowledge-transfer reports show it is a near-identical mechanical scaffold around a few PI-creative decisions; this campaign turns that into a skill that runs the checklist and spends interaction budget only on the creative steps. Track A (provenance, doctor, semver, doctor-tests) is sequenced before Track B so the skill builds on commands that actually exist. The whole campaign is governed by one non-negotiable principle: the LLM is an enhanced keyboard and checklist-runner — it elicits the PI's creative inputs (topic, INTENT, INBOX, cadence) and refuses to invent them.

## Reference Documents
- [R01 Approved plan](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the single source of truth this roadmap is a lossless bijective encoding of (Track A/B, action spine A-1…A-4/B-0…B-4, three hazards, PI-ownership guardrail)
- [R02 KT report usd-bio v1](../../__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md) — artifacts A–G: setup interview, cadence→cron map, INTENT skeleton, routine-prompt template, pre-flight checklist; the elicit-vs-execute principle
- [R03 KT report Hatchling v1](../../__reports__/kt_from_use_cases/async_setup_hatchling/01-knowledge_transfer_v1.md) — second use-case corroborating the mechanical-scaffold pattern
- [R04 working-async SKILL.md](../../skills/working-async/SKILL.md) — the companion skill that runs FSM cycles; working-async-setup bootstraps so cycles can run, then hands off
- [R05 wkas CLI reference](../../skills/working-async/scripts/wkas/docs/cli.md) — the 23-command surface, ubiquitous flags, exit-code taxonomy, commit authorship
- [R06 wkas-output-ux guidelines](../../__canons__/wkas-output-ux/00-guidelines_v0.md) — the output-UX canon wkas doctor must conform to (modes, colour roles, gutter, no-emoji)
- [R07 wkas-output-ux tokens](../../__canons__/wkas-output-ux/00-tokens_v0.md) — the c.*/t.*/l.*/m.* token vocabulary the canon is built on
- [R08 working-async references](../../skills/working-async/references/folder-spec.md) — folder-spec, git-discipline, wkas-patterns, cycle-protocol: substrate schema, branch/tag mechanics, LLM cookbook, per-cycle ordering
- [R09 managing-roadmaps and writing-reports skills](/Users/hacker/.claude/skills/managing-roadmaps/SKILL.md) — managing-roadmaps drives execution (BFS, depth = ordering); writing-reports produces B-0's test-definition report

## Goal
Ship a cold-start `working-async-setup` skill that elicits-not-invents the PI's inputs, riding on a `wkas` binary that reports its own provenance, self-diagnoses staleness via `wkas doctor`, and carries conventional-commit-driven semver.

## Pre-conditions
- [ ] Approved plan exists at `/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md`
- [ ] Both KT reports present under `__reports__/kt_from_use_cases/` (landed in `main` commit `50e05b6`)
- [ ] `wkas` source tree present at `skills/working-async/scripts/wkas/` with a Rust toolchain available
- [ ] `wkas.pi.branch` known for the working repo (governs PI HEAD gate, init, cycle-boundary merges)

## Success Gates
- ✅ `wkas --version` reports the source HEAD SHA; `wkas doctor` exits 0 on a fresh build and non-zero with a STALE rebuild line after an un-rebuilt source commit [run]
- ✅ A documented semver command bumps `Cargo.toml` past `0.1.0` from commit history and writes a `CHANGELOG.md` entry [run]
- ✅ `cargo test` green including the four doctor-state tests (OK / STALE / WARN-dirty / UNKNOWN) [run]
- ✅ `skills/working-async-setup/` exists (SKILL.md + 3 references + INTENT template), passes `quick_validate`, is symlinked into `~/.claude/skills/`, and a dry-run walks A0–A10 eliciting (never inventing) topic/INTENT/INBOX/cadence [run] [behavioral]
- ✅ The skill fires on "set up working async in this project" and does not mis-fire as `working-async` [behavioral]

## Status
```mermaid
graph TD
    provenance[A-1 Provenance Stamping]:::done
    semver[A-3 Semver Automation]:::inprogress
    post-foundations[Post-Foundations]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `provenance.md` | 📄 Leaf Task | ✅ Done |
| `semver.md` | 📄 Leaf Task | 🔄 In Progress |
| `post-foundations/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
