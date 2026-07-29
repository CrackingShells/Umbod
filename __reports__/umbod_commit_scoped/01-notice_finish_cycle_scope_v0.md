# finish-cycle scope discipline — Notice (v0)

Date: 2026-07-30

---
type: notice
title: Migrate finish-cycle's close commit onto commit_scoped
tag: gap
effort: M
reversibility: easy — one function body, behind an existing gate
evidence: verified
spotted-during: auditing all 11 libgit2 commit sites while fixing the ack phantom-dirty-index bug
date: 2026-07-30
status: deferred
---

## TL;DR
- `finish_cycle::commit_close_cycle` still builds its tree from the live on-disk index.
- Every sibling call site was migrated to `commit_scoped`; this one is now the outlier.
- The retype it requires risks crashing a cycle on a missing roadmap file.

## Context
The leak is currently **unreachable**: the L3 gate (`assert_clean_working_tree`, `finish_cycle.rs:976`, `include_untracked(true)`, one exempt path) refuses on any staged or untracked file before `commit_close_cycle` runs — verified empirically, it returns `E_REFUSED: working tree has untraced files`. So this is latent, not exploitable. It matters only if that gate is ever relaxed or a new path reaches the commit ahead of it, at which point the defect becomes live with no test watching.

## Scope Delta
- `commit_close_cycle` would build its tree via `git_ops::commit_scoped` instead of `scoped.index()` + `write_tree()`.
- `stage_roadmap_ref_mutations` (`finish_cycle.rs:1319-1370`) would be retyped from mutating a `git2::Index` in place to **returning** `Vec<PathBuf>`.
- That function's silent-skip tolerance for absent roadmap files must move into the caller — `commit_scoped` deliberately has no per-path missing-file tolerance, and its own comment notes `add_path` would otherwise error and abort the cycle.
- The suite appears to have no test constructing a roadmap-ref whose file is missing on disk; one would be needed before the retype is safe.
- Cheaper alternative, worth doing either way: a test pinning that the L3 gate blocks staged content *before* `commit_close_cycle`, making the safety property enforced rather than incidental.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | Uniform discipline across all five protocol-commit sites; the invariant holds by construction rather than by a gate two hundred lines upstream, and survives future changes to that gate. | Keeps the riskiest function in the crate untouched during a patch release. `stage_roadmap_ref_mutations`' conditional staging is subtle and correct today; the L3 gate genuinely does prevent the defect, so nothing is actually broken for users. |
| **Cost** | A retype of conditional-staging logic whose failure mode is a crashed cycle on a missing roadmap README — a worse outcome than the latent defect it prevents. Needs new coverage for the missing-file path first. | One call site stays inconsistent with the other four, defended only by a comment. If the L3 gate is later relaxed, the leak goes live silently, and the comment is the only thing pointing at the risk. |

## If Accepted — Next Step
Open a dedicated thread: first add the missing-roadmap-file test against current behaviour, then do the retype, then migrate — in that order.

## If Declined — Next Step
Keep the explanatory comment at `commit_close_cycle` as the durable record, and add the L3-gate-pinning test so the safety property is enforced rather than assumed. Revisit if the gate is ever relaxed.
