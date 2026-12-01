# umbod-short-flags

## Context
Campaign root, built on `52558e3` (tip of the unmerged `claude/project-name-topic-colors-afa7e9`) on integration branch `claude/umbod-short-flags-b863b9`. umbod has only three short flags today (`-t/--topic`, `-i/--id`, `-j/--jobs`), and `-t` is already inconsistent: `search-reports --topic` has none. This campaign gives short flags to the arguments worth one, coherently across the CLI, and guards that coherence. Ships unreleased in the next version together with the state-colored names: NO version bump in this campaign.

## Reference Documents
- [R01 approved plan](/Users/hacker/.claude/plans/system-reminder-you-are-operating-happy-hennessy.md) — inventory, letter table, exclusion reasons, test plan (one guard, one probe); mirrored in Gotchas, which is authoritative for implementers
- [R02 previous campaign](../umbod-project-state-color/README.md) — environment contract, baseline clippy warnings, regen_docs gotchas reused here

## Goal
Every umbod argument that warrants a short flag has one, each letter means exactly one long name across the CLI, and one guard keeps it that way.

## Pre-conditions
- [x] Integration branch `claude/umbod-short-flags-b863b9` at `52558e3`, clean
- [x] Environment contract measured: `cargo metadata` workspace_root = `<worktree>/skills/umbod/scripts/umbod`, target_directory = `<that>/target`; `CARGO_TARGET_DIR` unset; local cargo, no mamba env. Build and test at the worktree's own crate path, never the `~/.claude/skills/umbod` symlink
- [x] Baseline at `52558e3` (2026-12-01): `cargo test --no-fail-fast` 1477 passed, 0 failed; `cargo clippy --all-targets` exit 0 with the 4 known warnings (`too_many_arguments`, needless if-let, `collapsible_match`, `suspicious_open_options`); `help_letters.sh` runs and reports today's gaps (only `-t -i -j -h -V` exist)

## Success Gates
- ✅ `cargo test --no-fail-fast` reports 0 `test result: FAILED` and no new compiler warning, at the integration worktree crate path [run]
- ✅ `cargo clippy --all-targets` reports exactly the 4 baseline warnings, no new one [run]
- ✅ `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"` passes [run]
- ✅ All `tests/e2e/0*.sh` pass against the release binary (regression only; no new scenario) [run]
- ✅ `bash __roadmap__/umbod-short-flags/help_letters.sh <release-binary>` exits 0: every subcommand's `--help` shows exactly the letters of the locked table, no more, no fewer [run]
- ✅ The guard `short_flags_map_one_letter_to_one_long_name` was seen red under both named injections and on the pre-change code (recorded in the leaf report) [behavioral]
- ✅ `git diff 52558e3 -- skills/umbod/scripts/umbod/Cargo.toml skills/umbod/scripts/umbod/CHANGELOG.md` is empty [run]

## Gotchas
**LOCKED LETTER TABLE (decided with the PI 2026-12-01; report a defect rather than redesign).** One letter = one long name across the CLI; one long name = the same short (or none) on every command that has it.
New shorts: globals `-p/--project`, `-C/--directory`, `-F/--format`; `-A/--author` on init, pause, resume, reopen, close, priority, ack, begin-cycle, finish-cycle, inbox-ack; `-d/--detailed` (status); `-e/--explain` (next); `-c/--cycle` (log); `-t/--topic` (search-reports, new site); `-a/--append` (inbox); `-s/--status` and `-f/--full` (questions); `-o/--outcome` and `-n/--next-decision` (finish-cycle); `-r/--recursive` (discover).
Kept: `-t/--topic`, `-i/--id` (questions, answer, ask), `-j/--jobs` (discover), clap's `-h` and `-V`.
Full letter map: a append, A author, c cycle, C directory, d detailed, e explain, f full, F format, h help, i id, j jobs, n next-decision, o outcome, p project, r recursive, s status, t topic, V version.
**EXCLUDED (no short), with reasons.** E1 output switches: `--json` (already short), `--no-color` (rare; `NO_COLOR` env). E2 long name of 4 letters or fewer: `--show`, `--type`, `--from`, `--to`, `--hard`, `--add` (`--full` is the PI's one exception). E3 safety gates and destructive modes: `--confirm`, `--abort-prior`, `--replace`, `--dismiss`, `--clear`, `--withdraw`, `--remove`, `--no-tag`. E4 rare mode switches: `--revise`, `--rename`, `--reassign`, `--re-cycle`. E5 agent-only flags beyond the PI's two: `--resume`, `--artifacts`, `--roadmap-refs`, `--escalation-reason`, `--items`. E6 `--priority` on ask (`-p` is the global project; `--hard` is its shorthand).
**NO FLATTENING of `--author`.** The 10 author sites keep their own `#[arg]` (two role-specific doc strings); the guard enforces their consistency.
**TEST PLAN (one guard, one probe, nothing else).** Guard: a unit test `short_flags_map_one_letter_to_one_long_name` in `src/cli.rs`'s existing test module; `Cli::command()` via `clap::CommandFactory`, `.build()` so globals propagate, recursive walk of every subcommand, two maps `short -> {long}` and `long -> {Option<short>}`, each must be single-valued; failure message names the letter/long and the commands. Seen red under (1) `short = 't'` on discover `--recursive` and (2) `-t` absent from search-reports `--topic` (today's code). Probe: does clap's debug assert catch a global-vs-command collision in `cargo test`? Inject `short = 'p'` on ask `--priority`; yes → no third assertion; no → the guard gains a within-command check. Answer recorded, injection removed. Deliberately NOT tested: per-flag parsing (clap's), help wording (reviewer), new e2e variants (aliases resolve before handlers).
**`docs/cli.md`**: only the `**Examples**:` blocks are generated (`regen_docs`); the surrounding prose (quick reference, §2 global flags, "The `--author` flag", synopses, flag bullets) is hand-maintained and updated by `docs_sync`. Never hand-edit an Examples block. `regen_docs` runs a RELEASE binary: always `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"`.
**Skill docs** (`skills/umbod/SKILL.md`, `references/`) are agent-facing and keep long forms; edit only a place that enumerates a short and would become wrong.
**NO VERSION BUMP, NO CHANGELOG EDIT.** Commit types: `feat(cli)` for the shorts, `test(cli)` for the guard, `docs(cli)` for prose, `rdm(umbod-short-flags)` for roadmap bookkeeping. Trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
**FORMATTING.** The crate is not fmt-clean (~100 files); never reformat a file you do not otherwise touch.
**No emoji or glyphs** in CLI output.
**INTEGRATED VERIFICATION OUTCOME (2026-12-01).** Gates on the integrated HEAD: 1479 passed / 0 failed (the guard runs in both the lib and bin test binaries), clippy the 4 baseline warnings, `regen_docs --check` OK, `help_letters.sh` exit 0, e2e 01-08 all rc=0, no Cargo.toml/Cargo.lock/CHANGELOG diff. Adversarial review: one CONFIRMED finding, the questions table-mode `--status` bullet and two hints in `docs/cli.md` lacked `-s`, fixed in `6839938`. Short and long forms behaved byte-identically on every edge tried (`-fs all`, `-c0`, `-a=-x`, `-F json` vs `--json`, `-p`/`-C` on project/discover). Accepted, not fixed: the guard skips arguments with no long name (none exist; a short-only arg would be invisible to it); the guard checks consistency, not the table, which `help_letters.sh` covers; values starting with `-` need `=` or a glued form, identically for short and long (clap convention).

## Status
```mermaid
graph TD
    short_flags_and_guard[Short Flags And Guard]:::done
    docs_sync[Docs Sync]:::done
    next[Next]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `short_flags_and_guard.md` | 📄 Leaf Task | ✅ Done |
| `docs_sync.md` | 📄 Leaf Task | ✅ Done |
| `next/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `short_flags_and_guard.md` | `claude/umbod-short-flags-leaf-flags` | 2 (5048f49, 22a9a32), merge 87055b8 | probe answered No-then-Yes (see leaf); guard seen red x3 |
| `next/` | `claude/umbod-short-flags-b863b9` | 1 (6839938) | integrated gates green; verifier finding fixed |
| `docs_sync.md` | `claude/umbod-short-flags-leaf-docs` | 1 (7265f27), merge af47cc8 | gate amended to the file's `-x, --long` convention; regen check deferred to integrated gates |
