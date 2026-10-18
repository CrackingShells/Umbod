# umbod v0.11.0 — retire `repair` / `validate --fix`, harden the state umbod damages

## Context
Root of the v0.11.0 campaign, built on v0.10.0 (`ee798af`) plus the round-07 reports (`cf58d7e`). The round-07 audit showed `umbod repair` was the right tool in none of ~35 injected faults, its STATUS fixer was dead from birth, its INTENT placeholder destroys a non-UTF-8 brief, and the damage that really happens lives in git state — where umbod's own recovery advice deletes finalized cycles in a tagless clone. This campaign deletes `repair` and `validate --fix/--confirm`, removes every message that suggests umbod can repair state, makes finalized cycles indestructible, and fixes the reproduced prevention bugs. Produces the v0.11.0 release content.

## Reference Documents
- [R01 round-07 findings](../../__reports__/umbod-cli/07-repair_retirement_and_state_damage_findings_v0.md) — evidence tables, reproduced vs agent-reported damage, decisions taken with the PI
- [R02 repro corpus](../../__reports__/umbod-cli/07-repro/README.md) — `UMBOD_BIN=<bin> bash <script>`; the L2 verifier reruns it against the integrated binary
- [R03 deferred aggregate rows notice](../../__reports__/umbod-cli/07-aggregate_invalid_rows_notice_v0.md) — what per_topic_isolation deliberately does NOT do (v0.12.0)
- [R04 approved plan](/Users/hacker/.claude/plans/plan-for-your-recommendations-fizzy-kazoo.md) — outside the repo; mirrored in Gotchas, which is authoritative for implementers
- [R05 release runbook](../../skills/umbod/scripts/umbod/docs/release.md) — bump/tag sequence run on `main` after the merge
- [R06 output tokens canon](../../__canons__/wkas-output-ux/00-tokens_v0.md) — no glyphs or emoji; status is a coloured word

## Goal
`validate` is a pure detector, no command can destroy a finalized cycle, every mutating command is scoped and fail-closed, and no text anywhere suggests umbod repairs state.

## Pre-conditions
- [x] Integration branch `claude/umbod-repair-confirm-bug-51cdaa` at `cf58d7e` (v0.10.0 + round-07 reports)
- [x] Environment contract measured 2026-10-18 at `cf58d7e`: `cargo metadata` workspace root is the worktree crate (not the `~/.claude/skills/umbod` symlink); baseline `cargo test --no-fail-fast` 1424 passed, 0 `test result: FAILED`, 0 warnings; `regen_docs -- --check` green; clippy 4 distinct pre-existing warnings
- [x] Coordinator-direct pre-step landed in `3e6c882` before L1 worktrees were cut: `commit_single_file_change` delegates to `commit_scoped` (staged-file sweep fixed; unit test strengthened, e2e `01_pi_lifecycle.sh` red on v0.10.0)

## Success Gates
- ⬜ `cargo test --no-fail-fast` at the integration crate: 0 `test result: FAILED`, 0 warnings
- ⬜ `cargo clippy --all-targets` adds no warning beyond the 4 distinct pre-existing at `cf58d7e` (`shared/mod.rs:186` too-many-arguments, `ux/render/markdown.rs:112` unnecessary if-let, `shared/questions_view.rs:660` collapsible if, `tests/cmd_finish_cycle.rs:1657` suspicious_open_options)
- ⬜ `cargo build --release && cargo run --example regen_docs -- --check` passes; `tests/help_smoke.rs` asserts 26 subcommands
- ⬜ `umbod repair` and `umbod validate --fix` are clap errors (exit 2, "unrecognized subcommand" / "unexpected argument")
- ⬜ Scrub audit `git grep -niE "repair|--fix|auto-?fix|recreat|re-run|run \`umbod|pass --|recover|git restore|git checkout|commit or stash|commit them" -- skills/umbod/scripts/umbod/src skills/umbod/scripts/umbod/tests skills/umbod/scripts/umbod/examples skills/umbod/scripts/umbod/docs skills/umbod/SKILL.md skills/umbod/references skills/umbod-setup` returns only allow-listed hits (Gotchas)
- ⬜ R02 repro corpus rerun against the integrated release binary inverts every damaging v0.10.0 outcome listed in R01 (L2 verifier report)
- ⬜ All `tests/e2e/*.sh` pass; `git cliff --bumped-version --include-path "skills/umbod/**"` computes exactly `v0.11.0`

## Gotchas
**LOCKED DECISIONS (PI, 2026-10-18 — report a defect rather than redesign).** (1) Delete `umbod repair` and `validate --fix/--confirm` entirely; `validate` becomes a pure detector (exit 0 clean / 1 violations). (2) MESSAGING RULE: fault, refusal and advisory text describes the fault plus exact git facts (OIDs, ref names, file paths, "tags are not pushed by default") and NEVER prescribes a fix or names an umbod command or flag as a remedy. Plain help text may still describe what a flag does, without the words "recover"/"recovery"/"repair". (3) `finish-cycle` re-run completes its own interrupted transaction (creates the missing tag, finishes merge-back). (4) `finish-cycle` refuses up front when the PI branch is checked out in another worktree.
**ALLOW-LIST for the scrub audit (workflow guidance, not repair).** `selection.rs:90-99`, `next.rs:422`, `questions.rs:188,343`, `ack.rs:159,167`, `config.rs:269,333`, `shared/mod.rs:86`, `list.rs` unhealthy-project hints (`umbod --project <name> validate`, `umbod project <name> --reassign/--remove` — registry management and detection, not state repair); `git restore --staged` is NOT allowed (reword it); ordinary prose like "fixed-width", CHANGELOG.md, `__reports__/`, `__roadmap__/`. Any other hit is a defect.
**ADVISORIES ARE NOT VIOLATIONS.** Missing `refs/umbod/cycle-hashes` refs and finalized-but-untagged cycles are advisories, never `ViolationCode`s: the installed pre-commit hook is `exec umbod validate`, so a violation would block every manual commit in every clone.
**`cycle_seal` SEMANTICS (seal leaf; consumed by L2).** `Finalized` ⇔ tag exists, OR (HANDOFF.md + ARTIFACTS.md for that cycle are in HEAD's tree AND (the close commit is found by full-ancestry revwalk matching `commits::format_message(CommitType::Chore, slug, "close cycle-NNN")` OR the hash ref exists)). Files in HEAD with neither → `CommittedUnsealed`: fact-only refusal everywhere, never tagged. Repo-relative paths come from CANONICALIZED `topic.root` vs canonicalized workdir (macOS `/var` vs `/private/var`, see `inbox_ack.rs:603`). Unborn HEAD → nothing committed → `Open`.
**REGION OWNERSHIP (hard rule; touching another leaf's region is a reported finding, not a silent edit).** remove_repair_and_fix: `validate.rs` module doc + Step-3 fix block + `:570,650,717` + `ViolationCode::OrphanCycleDir` + `check_orphan_cycles` + `tests/validate_checks.rs:259`; `pi/validate.rs`; `repair.rs`; `cli.rs` Validate/Repair; `main.rs`; `pi/mod.rs`; `shared/mod.rs:67-81`; docs/cli.md `:41,57,66,81-82,170,185-187,701-798,1305`; `references/umbod-patterns.md:308-309`; `references/folder-spec.md:119`; `docs/semver-policy.md:21`. cycle_seal_guards: `cycles.rs`, `pi/status.rs`, `llm/abort_cycle.rs`, `begin_cycle.rs:9-12,232-267,443-458`, `finish_cycle.rs:576-669`, `cli.rs:560,587,595-596`, docs/cli.md `:282,523-527,1460-1483,1620-1632`, `references/umbod-patterns.md:265-281`. inbox_atomic_rewrite: `topics.rs` append_inbox/clear_inbox, `inbox_ack.rs:439-542`. git_checkout_safety: `git_ops.rs` merge_no_ff + checkout_branch + `CheckoutBlock` (+ `:137-146,274-293`), `begin_cycle.rs:117-128` error doc, `finish_cycle.rs` preflight before `write_cycle_files` + `:837-897`, `begin_cycle.rs:216-229`. L2 regions are listed in `hardening/README.md`.
**NEW TESTS.** Red first; strengthen an existing test in place before adding a new one; label every test NEW or STRENGTHENED in the report; prove non-vacuity by breaking the fix and watching the test go red. When a new test would append to a test file another sibling also edits, put it in a leaf-named file (e.g. `tests/seal_guards.rs`). Examples-block conflicts in docs/cli.md are resolved by re-running `regen_docs -- --write`, never by hand.
**SEMVER AND COMMIT TYPES.** Target v0.11.0 (`cliff.toml`: `features_always_bump_minor = true`, `breaking_always_bump_major = false`). The dirtree grammar rejects `!` and the repo's `rdm`/`report` types in leaf `Commit` lines, so leaves show plain types; the ACTUAL removal commit is `feat(umbod-cli)!:` with a `BREAKING CHANGE:` footer, and validate_detections' new-violation commit carries a second `BREAKING CHANGE:` footer (stricter validation for hook-enabled projects). Bookkeeping uses `rdm(...)`/`report(...)`.
**ENVIRONMENT.** Pure cargo, no mamba/uv. Run everything from `<worktree>/skills/umbod/scripts/umbod`, never the `~/.claude/skills/umbod` symlink (main checkout). Never share `CARGO_TARGET_DIR`: `regen_docs` reads `<crate>/target/release/umbod`. Test gate = `cargo test --no-fail-fast 2>&1 | tee test.log` then `grep -c "test result: FAILED" test.log` is 0 (stable cargo has no JSON test output). e2e scripts that run a real `git commit` or non-FF `git merge` use the lib.sh PATH shim or `--no-verify` (`tests/e2e/lib.sh:60-72`).
**ANNOTATION VOCABULARY.** Grit-style: `// CAST:`, `// EXHAUSTIVE:`, `// BORROW:`, `// INDEX:`, `// EXPLICIT:`. Every new exhaustive `match` carries `// EXHAUSTIVE:`.
**LEVEL-1 VERIFIER ATTACKS.** `cycle_seal` on unborn HEAD, a symlinked or subdirectory project, a hand-committed HANDOFF; `abort-cycle` and `begin-cycle --abort-prior` on a finalized-untagged cycle leave the dir byte-identical; reclaim never unlinks a HEAD-tracked file; an INBOX append racing an ack is never lost; a dirty tracked tree survives the begin-cycle sync and the refusal precedes the ref move; worktree refusal from both the primary and the linked side, PI ref unmoved; an unrelated staged file survives `pause`/`priority` (coordinator pre-step); residual remedy strings via the scrub regex; `repair` and `validate --fix` are clap errors; no leaf edited outside its region.
**LEVEL-1 OUTCOMES (recorded at level close, 2026-10-18).**
(1) All four leaves merged after rebase; one docs/cli.md conflict (begin-cycle exit-7 row) resolved by combining both leaves' wording; 1391 passed after the last merge. Coordinator fixed a stale `acquire_cycle_lock` comment in `b6d3a01`.
(2) PROCESS: the level-1 verifier ran `07-repro/audit/t5.sh` from inside the repo; the script sourced `./lib.sh` relative to cwd and committed a junk file onto the integration branch (`27d943c`). Dropped with `git reset --keep b6d3a01`; corpus fixed in `b39c389` so every script sources by path and works only under `$UMBOD_REPRO_WORK`.
(3) VERIFIER F1, BROKEN, routed to level 2 finish_cycle_transaction (now a named Success Gate there): finish-cycle on a finalized-untagged cycle still rewrites HANDOFF.md, chmods the triple, relaxes WORKLOG to 0666 and force-restores STATUS.md, because reclaim and `write_cycle_files` run before any seal check.
(4) VERIFIER F2, BROKEN (pre-existing): abort-cycle / `--abort-prior` ignored finish-cycle's `cycle.lock` and could delete a cycle mid-finish. Routed to the seal implementer.
(5) VERIFIER F4: inbox-ack archived `INBOX-consumed.md` into a finalized cycle dir; routed to the inbox implementer (refuse without an Open cycle). Also the `inbox_ack.rs` "Re-read INBOX" instruction.
(6) VERIFIER F6: an untracked collision in `checkout_branch` exited 15 instead of 7; routed to the checkout implementer with the two `init.rs` state-fault remedies.
(7) ACCEPTED BY DESIGN: an `Open` cycle remains deletable by the explicit `--abort-prior`/`abort-cycle` (incl. a concurrent session's uncommitted WORKLOG, R02 S5.3) and on unborn HEAD; finish-cycle refuses in the "PI on main in the primary worktree, worker in a linked worktree" layout (locked decision 4); subdirectory projects fail closed in cycle commands (pre-existing). KNOWN, low: a crash during `write_atomic` leaves `.INBOX.md.tmp`, and `.umbod/inbox.lock` is untracked where `.umbod/` is not gitignored — either trips finish-cycle's L3 gate until removed.
(8) ALLOW-LIST RULING: usage and workflow guidance is not repair advice and is allowed — `diff.rs` "pass --from N", `discover` "pass --confirm to register", `list.rs:157` "run `umbod discover`", `priority.rs:88` "reopen first with `umbod reopen --confirm`", `show.rs:314` full-id hint, `config.rs:177` registry naming, umbod-setup "re-run doctor" (environment), `docs/cli.md` install instructions, descriptive comments mentioning `git checkout`/re-run. State-fault remedies are not allowed.
(9) TEST ENV: do not export `NO_COLOR` when running `cargo test`; 47 colour-asserting unit tests fail under it (pre-existing).
**VERIFICATION.** One adversarial verifier per level on the integrated level tip (attack lists in each level's README). Verifier findings go back to the SAME implementer via SendMessage; worktrees stay alive until the level verifier passes.

## Status
```mermaid
graph TD
    remove_repair_and_fix[Remove Repair And Fix]:::inprogress
    cycle_seal_guards[Cycle Seal Guards]:::inprogress
    inbox_atomic_rewrite[Inbox Atomic Rewrite]:::inprogress
    git_checkout_safety[Git Checkout Safety]:::inprogress
    hardening[Hardening]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `remove_repair_and_fix.md` | 📄 Leaf Task | 🔄 In Progress |
| `cycle_seal_guards.md` | 📄 Leaf Task | 🔄 In Progress |
| `inbox_atomic_rewrite.md` | 📄 Leaf Task | 🔄 In Progress |
| `git_checkout_safety.md` | 📄 Leaf Task | 🔄 In Progress |
| `hardening/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
