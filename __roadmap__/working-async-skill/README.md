# working-async-skill

## Context

Builds the `working-async` skill — a substrate-neutral protocol for asymmetric human↔LLM async work cycles. Composes with the existing `managing-roadmaps`, `writing-reports`, and `committing-changes` skills. The skill ships with a Rust CLI (`wkas`) that algorithmically enforces the state machine and folder protocol, so the LLM does not have to internalize structural invariants. Lives at `skills/working-async/` once delivered.

## Reference Documents

- [R01 design plan](/Users/hacker/.claude/plans/yeah-but-i-told-sequential-whale.md) — Approved design plan covering the FSM, folder protocol, `wkas` CLI surface, team-leader methodology, runtime compatibility, and verification walkthrough.
- [R02 create-reporting-skill](../create-reporting-skill/) — House-style precedent for skill-creation campaigns in this playbook.
- [R03 managing-roadmaps SKILL](../../skills/managing-roadmaps/SKILL.md) — Status FSM and `dirtree-rdm` patterns this skill composes with.
- [R04 committing-changes SKILL](../../skills/committing-changes/SKILL.md) — Commit-message discipline the cycle protocol delegates to.

## Goal

Deliver a fully authored and buildable `working-async` skill: `SKILL.md` with team-leader methodology section, six reference docs, a Rust `wkas` workspace under `scripts/wkas/`, an `init`-time pre-commit hook installer, and a verified end-to-end walkthrough on a low-stakes topic.

## Pre-conditions

- [ ] Design plan approved (it is — at the path above)
- [ ] Rust toolchain available (`cargo --version`)
- [ ] `dirtree-rdm` available (it is — sibling skill)
- [ ] User authoring `writing-reports` extension separately; `working-async` references reports generically only

## Success Gates

- ✅ `skills/working-async/SKILL.md` exists with team-leader methodology section and a build-bootstrap paragraph; passes frontmatter validation
- ✅ Six reference docs at `skills/working-async/references/` (folder-spec, cycle-protocol, git-discipline, honesty-contract, verifier-mandate, wkas-cli)
- ✅ `skills/working-async/scripts/wkas/` builds via `cargo build --release` with no warnings; binary at `target/release/wkas` runs `wkas --help` cleanly
- ✅ All 16 `wkas` commands from the design (init, status, show, asks, next, validate, pause, resume, reopen, close, priority, inbox, ack, wake, diff, begin-cycle, finish-cycle, abort-cycle, ask, inbox-ack) implemented with role-tagged help text
- ✅ Pre-commit hook installed by `wkas init` blocks commits with malformed STATUS frontmatter or hand-written cycle dirs
- ✅ End-to-end walkthrough on a low-stakes topic completes cleanly: cold-start cycle → PI signal → auto-flip → next cycle → hard-block → unblock → escalation → close, all replayable from `cycle/<topic>/<NNN>` git tags

## Gotchas

- The skill must remain **product-neutral**: no mention of Cowork, OpenClaw, or any specific runtime in `SKILL.md`. Runtime-specific notes go in a companion README at publish time.
- The `writing-reports` extension is being authored by the user separately; `working-async` must not bind to specific report type names. Cycle protocol says "produce at least one stakeholder-reviewable report per cycle" generically.
- The `state: stalled` brake (counter `cycle-done-without-resolution`, default threshold 3) must surface as a yellow warning in `wkas status` / `wkas asks` *before* the stall fires — engineered to nudge, not surprise.
- Auto-flip predicates use **content-hash**, not mtime — mtimes are unreliable on iCloud/Dropbox/VirtioFS shares.
- Branch model is **`git worktree`-per-active-topic**, NOT `git checkout` switching. Avoids working-tree thrash at scale.
- Pre-commit hook is the load-bearing enforcement against the LLM bypassing `wkas` by hand-writing cycle dirs.

## Status
```mermaid
graph TD
    cargo_scaffold[Cargo scaffold and CLI parser stub]:::done
    cli[wkas CLI implementation]:::planned
    skill_content[SKILL.md and reference docs]:::planned
    amendment_a1[Amendment A1: PI workflow drift remediation]:::amendment
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `cargo_scaffold.md` | 📄 Leaf Task | ✅ Done |
| `cli/` | 📁 Directory | ⬜ Planned |
| `skill_content/` | 📁 Directory | ⬜ Planned |
| `amendment_a1/` | 📁 Directory | 🔵 Amendment |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|
| A1 | 2026-05-07 | __reports__/A1/working_async_pi_workflow_drift/00-gap_analysis_v0.md | [ "amendment_a1/git_ops_drop_worktree_api.md", "amendment_a1/wake_returns_manifest_only.md", "amendment_a1/ack_commits_pi_edits.md", "amendment_a1/plan_reconciliation.md", "amendment_a1/init_rewrite/init_commits_on_main.md", "amendment_a1/init_rewrite/propagation/revise_references.md", "amendment_a1/init_rewrite/propagation/update_tests.md" ] | PI UX drift: wkas init committed PI files only on topic/<slug> in a wkas-owned worktree; PI cannot edit INTENT.md at the conventional project-root path. Amendment moves PI files to main, drops worktree-mgmt API (runtime owns worktrees), enhances wkas ack with a pi-ack commit type, and reschedules the walkthrough verification leaf to run after the corrective work. |

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
