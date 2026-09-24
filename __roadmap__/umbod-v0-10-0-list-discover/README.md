# umbod v0.10.0 — `umbod list` and a parallel `discover`

## Context
Root of the v0.10.0 minor campaign, built on v0.9.2 (`fb66435`). The project registry shipped in v0.9.0, but its listing hides under bare `umbod project` — the PI forgot it existed, which is the evidence that the cross-project level of the CLI is not discoverable. Separately, `umbod discover --recursive` is a single sequential `walkdir` pass (`src/commands/discover.rs:203`) that prints nothing until done. This campaign adds `umbod list` as the top rung of a zoom ladder (`list` → `status` → `show`) and gives `discover` a parallel walk with `-j/--jobs` and a stderr progress line. Produces the v0.10.0 release content.

## Reference Documents
- [R01 approved plan](/Users/hacker/.claude/plans/system-reminder-you-are-operating-functional-panda.md) — locked design decisions taken with the PI, outside the repo; mirrored in Gotchas, which is authoritative for implementers
- [R02 semver policy](../../skills/umbod/scripts/umbod/docs/semver-policy.md) — `feat` bumps minor; this campaign targets v0.10.0, so `feat` is allowed
- [R03 release runbook](../../skills/umbod/scripts/umbod/docs/release.md) — the bump/tag sequence run on `main` after merge
- [R04 output tokens canon](../../__canons__/wkas-output-ux/00-tokens_v0.md) — no glyphs or emoji; status is a coloured word; ASCII `...` truncation
- [R05 discover leaf of v0.9.0](../project-api/surface/handlers/discover_command.md) — the original walk semantics the parallel walk must preserve

## Goal
Make the cross-project level of umbod obvious (`umbod list`) and make `umbod discover --recursive` fast and visibly alive, without changing any existing output contract.

## Pre-conditions
- [x] Integration branch `claude/umbod-ux-updates-c8ae87` exists and is level with `main` (`fb66435`)
- [x] Environment contract measured: `cargo metadata --no-deps --format-version 1 | jq -r .workspace_root` in the integration worktree prints `.../umbod-ux-updates-c8ae87/skills/umbod/scripts/umbod`, never the `~/.claude/skills/umbod` symlink (which resolves to the main checkout)
- [x] Baseline `cargo test --no-fail-fast` green: 1355 passed, 0 `test result: FAILED`, 0 warnings, measured 2026-09-24 before any dispatch
- [x] Baseline `cargo run --example regen_docs -- --check` green ("Examples blocks already match the real capture")

## Success Gates
- ✅ `cargo test --no-fail-fast` reports 0 `test result: FAILED` and 0 warnings at the integration worktree crate path (1424 passed at `ad97b00`)
- ✅ `cargo clippy --all-targets` adds no warning beyond the 2 pre-existing at `fb66435` (`shared/mod.rs::questions` too-many-arguments, `tests/cmd_finish_cycle.rs` suspicious_open_options) — gate corrected at level-1 close: the original "clean" was written without measuring the baseline
- ✅ `bash tests/e2e/07_project_discover.sh` passes, including the `list` scenario and the `-j 1` vs `-j 4` byte-identical stdout check
- ✅ `cargo run --example regen_docs -- --check` passes; `tests/help_smoke.rs` asserts 27 subcommands
- ✅ `umbod list --json | jq -e 'type == "array"'` succeeds against the PI's real registry
- ✅ `umbod discover ~/Documents --recursive 2>err.txt | cat` leaves `err.txt` empty (no progress bytes off-TTY)
- ✅ `__reports__/umbod-cli/06-discover_parallel_walk_findings_v0.md` records median wall time at `-j 1/2/4/8` vs the v0.9.2 binary, and an empty real-tree parity diff
- ✅ `git cliff --bumped-version --include-path "skills/umbod/**"` computes exactly `v0.10.0` (measured at `ad97b00`); all eight `tests/e2e/0*.sh` pass

## Gotchas
**LOCKED DESIGN — `umbod list` (decided with the PI; report a defect rather than redesign).** Human view is a table only, no `--detailed`. Columns, one row per registered project, sorted by name: `project` (with a `(here)` suffix on the project that the global `--project`/`--directory`/cwd resolves to), `health`, `open`, `needs-you`, `idle(days)`, `path`. There is deliberately NO `open-Qs` column: the PI asked for a DRY table and questions are folded into `needs-you`. Per-state breakdown lives one zoom down in `umbod --project X status`; JSON still carries `open_questions` and `by_state` for scripts.
**`needs-you` DEFINITION.** A topic counts once iff its stored state is `needs-pi-review`, `stalled`, or legacy `blocked`, OR it has at least one open question (hard or soft). `paused` and `closed` never count; `closed` topics are also excluded from `open`. `blocked` is normally a DERIVED overlay (open hard question, computed at read time by `show`/`next`), never persisted — any open question already counts, so no overlay computation is needed here; only the legacy stored `Blocked` state needs an explicit arm.
**`health` VALUES.** `ok`; `missing` (resolved registry path does not exist); `not-a-project` (exists, no `__threads__/`); `unreadable` (`enumerate_topics` or a per-topic `count_open` returned an error). One bad project NEVER aborts the list — it gets its own row with `-` fields and a `warn:` callout naming its remedy. Exit 0 unless the registry file itself fails to load.
**DO NOT REUSE `build_row_view` FOR COUNTING.** `status.rs:402` does `count_open(topic).unwrap_or(0)`, silently turning a malformed QUESTIONS.md into zero questions. For `status` that is existing behaviour and stays; for `list` it would hide attention, so `list` calls `crate::questions::count_open` itself and maps an error to `unreadable`. `build_row_view` also validates HANDOFF and reads stall counters — wasted work across projects. Reuse only `compute_age_days` (made `pub(crate)`).
**FILESYSTEM ONLY.** `list` never opens a git repository. Orphan cycles and commits stay in `status`/`show`.
**NO OUTPUT-CONTRACT CHANGES.** `umbod status`, `umbod show` and `umbod project --json` output must stay byte-identical. Bare human `umbod project` gains one trailing hint line only.
**LOCKED DESIGN — `discover`.** Recursive walk moves to `ignore::WalkBuilder` parallel mode, the one code path for every `-j` value: `standard_filters(false)` (NO gitignore semantics — gitignore-awareness would silently change which projects are found), `follow_links(false)`, and a `filter_entry` reproducing today's rule exactly (never prune the root; below it prune dot-prefixed dirs and `__threads__`). Walk errors are skipped silently, as today. Results are collected then sorted. The non-recursive branch is unchanged. `walkdir` STAYS a dependency — `src/commands/pi/search_reports.rs::walk_reports` still uses it.
**PROGRESS GOES TO STDERR, AND ONLY ON A TTY.** The final result stays on stdout via `emit_view`. The progress line is drawn only when `std::io::stderr().is_terminal()` AND the output mode is Human; never in `--json`/`--format llm`; first draw after 250 ms; redraw at most 10 Hz; words only, no spinner glyphs (R04); cleared with `\r` + erase-line before the result is printed and on every early-return error path.
**JOBS DEFAULT.** `min(4, std::thread::available_parallelism())`, falling back to 1 if that call errors. clap rejects `0`. The PI asked for "at least two, if not four"; the measure leaf tests whether 4 is right.
**SEMVER.** Target is v0.10.0. `feat` is allowed for the two new capabilities; everything else uses `refactor`, `fix`, `test`, `docs`, `rdm` or `report`. Nothing may be typed `feat!` or carry a `BREAKING CHANGE:` footer.
**LEVEL-1 OUTCOMES (recorded at level close, 2026-09-24).**
(1) ACCEPTED DEVIATION, list: paths render unabbreviated. The spec asked for `~` abbreviation in human mode, but `Field::Path` is shared and has no per-command abbreviation hook; adding one would change `umbod project`'s human output, violating the no-contract-change rule. The spec was wrong, not the implementer.
(2) SPEC DEFECT, list, fixed by coordinator in `d542261`: the spec said to swallow every root-resolution failure into "no `(here)` marker", so `umbod --project typo list` exited 0 where every other command exits 4. Now only an implicit cwd degrades; an explicit `--project`/`--directory` propagates. Pinned by `list_unknown_project_flag_is_notfound`.
(3) REAL DIVERGENCE CAUGHT BY THE ORACLE, discover: `ignore` 0.4.33 builds the root entry via `fs::metadata` regardless of `follow_links`, so a symlinked root reported `is_dir()` where walkdir's did not. `candidate_dirs_recursive` excludes a symlinked root itself, matching v0.9.2; pinned by `parity_symlink_root`.
(4) Implementer under-reported clippy (said 2 pre-existing; there was a 3rd, new, in `group_thousands`); fixed in `f540275`. `--jobs` help text trimmed of implementation rationale in `e2c94b5`.
(5) Rebase of discover onto list conflicted only in `tests/e2e/07_project_discover.sh` (two appended blocks); resolved keeping both; re-verified: 1419 passed, 0 failed, e2e 49/49, regen `--check` green.
**LEVEL-2 OUTCOMES (recorded at campaign close, 2026-09-24).**
(6) VERIFIER, BROKEN, fixed in `7ef08dc`: `-j` accepted any `u16`; `-j 65535` made `ignore` spawn threads until the per-user process limit, then panicked with exit 101 outside the exit-code taxonomy. `--jobs` is now bounded `1..=64` in the handler (`MAX_JOBS`), pinned by `discover_jobs_out_of_range_is_invalid_argument`.
(7) VERIFIER, SUSPICIOUS, fixed in `7ef08dc`: `(here)` compared the literal cwd for equality, so running `list` from `__threads__/<topic>/` marked nothing. It now marks the deepest registered ancestor-or-self; pinned by `list_marks_here_from_a_subdirectory_of_the_project` and `list_marks_only_the_deepest_enclosing_project`. Root resolution for every other command is unchanged.
(8) All other attacks HELD, including `status`/`show`/`project --json` byte-identical to v0.9.2 and real-tree `~/Documents` parity.
(9) MEASURED (round-06 findings): default `-j 4` is 3.2x faster than v0.9.2 on `~/Documents`; `-j 8` is 15% faster still at +50% system CPU; `-j 16` regresses; `-j 1` is 17% slower than the old sequential walk (single-code-path cost, accepted). Default kept at `min(4, CPUs)` pending PI confirmation.
(10) The leaf `Commit` lines for `verify_integrated`/`discover_parallelism_findings` use `docs(...)` only because the dirtree grammar rejects the repo's own `rdm`/`report` types; actual commits use `rdm`/`report` per repo vocabulary. Both types are non-bumping, so semver is unaffected.
**ANNOTATION VOCABULARY.** The crate uses Grit-style annotations: `// CAST:`, `// EXHAUSTIVE:`, `// BORROW:`, `// INDEX:`, `// EXPLICIT:`. Every new exhaustive `match` carries `// EXHAUSTIVE:`; every `as` cast carries `// CAST:`.

## Status
```mermaid
graph TD
    list_command[List Command]:::done
    discover_parallel_walk[Discover Parallel Walk]:::done
    measure[Measure And Verify]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `list_command.md` | 📄 Leaf Task | ✅ Done |
| `discover_parallel_walk.md` | 📄 Leaf Task | ✅ Done |
| `measure/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
