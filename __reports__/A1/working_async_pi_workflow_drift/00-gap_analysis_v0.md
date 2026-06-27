# Gap Analysis: umbod-skill — PI workflow drift around worktree management

## Problem Statement

The implemented `umbod init` makes the worktree-per-active-topic mechanism visible to the PI: it creates `<project>/.umbod/worktrees/<slug>/`, scaffolds the four PI-facing files (STATUS / INTENT / INBOX / QUESTIONS) only on `topic/<slug>` inside that worktree, and presents the worktree path as the success-message punchline. The PI's natural action — `vi __threads__/<slug>/INTENT.md` from the project root on `main` — fails because nothing exists at that conventional path. Worktree management was supposed to be an LLM-side mechanism for git-history isolation; the implementation leaks it into the PI's day-to-day editing path.

## Evidence

Reproduced on `2026-05-07` in `tests/test_1/` (a fresh sandbox set up exactly per the validation operations procedure). Sequence:

1. `cd /Users/hacker/Documents/explore/async_work_style/tests/test_1`
2. `umbod init crp` → output: `✓ initialized topic crp: branch topic/crp, worktree /Users/hacker/Documents/explore/async_work_style/tests/test_1/.umbod/worktrees/crp`
3. `ls __threads__/crp/` → `gls: cannot access '__threads__/': No such file or directory` (no `__threads__/` exists at project root)
4. `ls .umbod/worktrees/crp/__threads__/crp/` → `INBOX.md  INTENT.md  QUESTIONS.md  STATUS.md` (the four files exist only in the worktree)
5. `git branch -v` (in main tree) → `* main 64760ab chore: scaffold test_1 sandbox baseline` and `+ topic/crp c45cfc8 feat(crp): scaffold topic`
6. `git diff main topic/crp -- __threads__/crp/` shows the four files added on `topic/crp` only.

The PI cannot find `INTENT.md` at the conventional path the folder-spec teaches. They must learn the worktree mechanism, `cd` into a CLI-managed indirection directory (`.umbod/worktrees/<slug>/`), and edit there — exactly the experience the design plan's "PI's main working tree is undisturbed" promise implies should not happen.

## Root Cause

Two compounding errors in the leaf-vs-plan derivation:

1. **Misinterpretation of "main is undisturbed."** The plan uses the phrase to refer to **git history** (the `main` branch should not receive direct LLM cycle commits; cycle commits go on `topic/<slug>` and are merged back via `--no-ff` only at topic close). The implementing leaves and sub-agents read "main is undisturbed" as the **filesystem main working tree**, which led them to keep `__threads__/<slug>/` off main entirely. Sequel-effect: the four files got committed only on `topic/<slug>`, only visible inside the topic's worktree.

2. **Plan-text said `umbod init` creates a worktree, plan-spirit said worktrees are an LLM mechanism.** Plan line 517 (Topic lifecycle subsection) literally lists worktree creation as a side effect of `umbod init`. Plan line 540 (Git discipline subsection) describes the worktree as "where the LLM works" with "PI's main working tree undisturbed." The two subsections are coherent under the corrected interpretation (PI files on main; LLM cycles on topic branch in some worktree managed by the runtime). They are incoherent under the implementation's interpretation (PI files on topic branch only; PI must enter worktree to edit). The leaves quoted the plan-text faithfully without surfacing the latent tension.

The verifier sub-agent prescribed by the skill itself (`references/verifier-mandate.md`) was never instantiated during the campaign's execution. Had it been, drift verdicts on `module_git_ops` and `cmd_pi_lifecycle` would have caught both errors at their respective leaves.

## Impact Assessment

- **Scope:** PI UX broken on the very first PI command (`umbod init`). The walkthrough leaf — currently inprogress in `tests/test_1/` — is blocked because the sandbox's PI files are inaccessible at the documented path. Every walkthrough verification step that touches the four files is impossible to execute as written without the corrective work.
- **Dependencies:** `cmd_pi_lifecycle::run_init` calls `git_ops::create_worktree` + `ensure_gitignore_entry`. Tests in `tests/git_worktree.rs` and `tests/cmd_init.rs` lock in the broken behavior. Reference docs `git-discipline.md`, `cycle-protocol.md`, `umbod-cli.md`, `folder-spec.md` carry stale wording. The plan file itself has stale lines (140–141, 517–518, 535–540, 577).
- **Risk if unaddressed:** Walkthrough cannot complete cleanly. PI cannot use the skill on real topics. The skill's distributability is compromised because the skill content (SKILL.md + references) and the implemented behavior diverge — a downstream user reading the docs cannot operate the CLI.

## Proposed Solution

Treat the four PI files as project-root data, like `__roadmap__/` and `__reports__/`. Decouple worktree lifecycle from `umbod`:

1. `umbod init` commits the four files into `<project>/__threads__/<topic>/` on the **main** branch, then creates `topic/<slug>` from that commit. No worktree side effect.
2. Drop `create_worktree` / `remove_worktree` / `ensure_gitignore_entry` from `git_ops`'s public API. Worktree creation/teardown is delegated to the runtime that fires the LLM cycle agent (Cowork / `claude --print` / scheduled task) — `umbod` does not own it.
3. `umbod wake` returns the manifest paths only; it does not switch any working tree.
4. `umbod close` does state transition + optional `--no-ff` merge of `topic/<slug>` into main. No worktree-removal step (there is no worktree umbod owns to remove).
5. Enhance `umbod ack` per the `umbod-ack-commits-pi-edits` strand: commit any pending edits to the four PI files (using a new `CommitType::PiAck` for greppability), so the PI's "edit then ack" flow naturally lands the diffs in main's git history that the next cycle agent will see via `umbod diff`.
6. Reword affected reference docs and the plan file's three stale clusters to match the corrected reading.

Worktrees still exist as a git mechanism — they just become a runtime concern. The plan's review-finding C2 ("worktree-per-active-topic addresses git checkout thrash") stays valid; it's just that the runtime, not `umbod init`, owns those worktrees.

## Recommendations

1. **Immediate (this amendment, A1):** rewrite `umbod init`, drop the worktree API, fix `wake`, enhance `ack`, propagate to reference docs / tests / plan file. Then re-run the walkthrough on a fresh `tests/test_2/` sandbox.
2. **Architectural:** record the "PI files on main; LLM cycle artifacts on topic/<slug>" decoupling in the architecture report (sibling `01-architecture_v0.md`).
3. **Process:** for any future amendment of comparable scope, instantiate the verifier sub-agent prescribed by the skill before merging each leaf's implementation. The skill documents the loop; we now have evidence that skipping it costs measurable PI-UX regression.
4. **Future cycle (V2 or later):** the skill could optionally surface `umbod worktree create <slug> <path>` as a *convenience wrapper* over `git worktree add`, but only as a non-load-bearing helper for the human running the runtime by hand — never as a side effect of a PI-state command.
