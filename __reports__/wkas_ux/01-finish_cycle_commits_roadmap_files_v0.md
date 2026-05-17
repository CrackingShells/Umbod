# wkas_ux — Notice: Stage roadmap files modified by `dirtree-rdm` in close commit (v0)

Date: 2026-05-08

---
type: notice
title: Stage roadmap files modified by dirtree-rdm in close commit
tag: gap
effort: S
reversibility: easy (additive staging; mirrors the --artifacts fix pattern)
evidence: verified
spotted-during: PI review of walkthrough-fixes-cycle-0 — noted that the just-merged auto-commit of --artifacts paths has a matching gap for --roadmap-refs paths, traced via reading commit_close_cycle source
date: 2026-05-08
status: implemented
implemented: 2026-05-12
implemented-in: task/honesty-contract-strict-l3-gate
implementation-note: The strict-L3 honesty-contract model dropped --artifacts auto-staging (agent commits artifacts directly per the honesty mandate) but kept --roadmap-refs auto-staging — dirtree-rdm mutates roadmap files INSIDE finish-cycle (after the L3 gate fires), so the agent cannot have committed those exact mutations ahead of time. commit_close_cycle now stages the ref + every README.md from the ref's directory up to __roadmap__/<topic>/, exactly the Scope Delta this notice prescribed.
---

## TL;DR
- Stage `__roadmap__/<topic>/` files `dirtree-rdm` modifies into the close commit.
- Bug-class identical to the just-merged `--artifacts` fix; same orphan-files shape.
- ~30 LoC in `commit_close_cycle` + 2 tests; mirrors a pattern already in place.

## Context

`wkas finish-cycle` shells out to `dirtree-rdm.sh update <ref> <status>` for each `--roadmap-refs` arg when the cycle outcome derives a status (`proposed-resolution → done`, `blocked-on-questions → blocked`). `dirtree-rdm` writes back to the leaf's own `.md` and to every ancestor `README.md` between the leaf and `__roadmap__/<topic>/` (Mermaid status block + Nodes table + Progress table). The close commit's selective scratch index in `commit_close_cycle` is passed only `args.artifacts` — `roadmap_refs` is never staged. Result: every cycle that updates a roadmap leaves orphaned uncommitted files in the working tree. Not yet observed in the V0 walkthrough because the `crp` topic has no roadmap; will fire on first roadmap-promoted topic.

## Scope Delta

- Extend `commit_close_cycle`'s signature to also accept `roadmap_refs: &[String]`.
- For each ref: walk up the path from the ref to `__roadmap__/<topic>/` (inclusive); stage the ref itself + every `README.md` encountered on the walk.
- Restrict to paths under `<project_root>/__roadmap__/<topic>/` (parallel to the existing `__reports__/<topic>/` restriction on `--artifacts`); foreign-prefix paths produce a stderr warning + skip.
- The walking algorithm matches `dirtree-rdm`'s actual write-pattern; no scope-creep beyond what dirtree-rdm itself touched.
- New tests: happy-path (ref + ancestor READMEs land in the close commit's tree); foreign-prefix (warned + not in tree); leaf-update-with-Tier-1-roadmap (single ancestor README); leaf-update-with-Tier-3-roadmap (multiple ancestor READMEs).

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | Closes the parallel bug-class to `--artifacts`; clean tree post `finish-cycle` even on roadmap-promoted topics; consistent staging contract across every `dirtree-rdm`-modified path | `dirtree-rdm` already soft-fails on missing skill (stderr `note:` rather than abort); cycles still close successfully today on topics without roadmaps; the recent walkthrough-fixes-cycle-0 set is fresh in milestone history and a follow-on commit churns it |
| **Cost** | ~30 lines in `commit_close_cycle` + 2-4 tests; one more place that knows about `__roadmap__/<topic>/` as a managed prefix; expands `commit_close_cycle`'s signature | First roadmap-promoted topic in any future walkthrough re-introduces the orphan-state class the recent fix-set was specifically eliminating; PI must remember to `git add __roadmap__/ && git commit` manually after every cycle that derives a roadmap-status update |

## If Accepted — Next Step

Open `task/finish-cycle-commits-roadmap-refs`. Dispatch the rust-conventions agent with a prompt mirroring the `--artifacts` fix's shape (scratch-index overlay restricted to `__roadmap__/<topic>/`, walk-up-and-stage every `README.md`). Dispatch verifier before merge.

## If Declined — Next Step

Archive. The orphan state is bounded; the PI can manually `git add __roadmap__/ && git commit -m "chore(<topic>): roadmap status update for cycle-NNN"` after each cycle that triggers a `dirtree-rdm` update. Document the manual step in `cycle-protocol.md`'s post-cycle section so the PI is not surprised.
