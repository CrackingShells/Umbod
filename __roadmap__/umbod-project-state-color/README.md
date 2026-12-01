# umbod — project names colored by topic-state rollup

## Context
Campaign root, built on v0.11.0 (`d689558`) on integration branch `claude/project-name-topic-colors-afa7e9`. `umbod project` and `umbod list` paint every project name as `Field::Id` (muted grey, `src/ux/render/human.rs:399`), so the PI cannot see at a glance which project needs attention. The v0.10.0 decision to keep `umbod project` a pure registry view is reversed by the PI. This campaign colors each name with the state color of its most urgent topic and carries the same state as a word in machine output. Produces unreleased content for the next version: NO version bump in this campaign.

## Reference Documents
- [R01 approved plan](/Users/hacker/.claude/plans/i-want-a-little-gleaming-thompson.md) — decisions taken with the PI and the test plan (guards G1–G5, probe P1); mirrored in Gotchas, which is authoritative for implementers
- [R02 output tokens canon](../../__canons__/wkas-output-ux/00-tokens_v0.md) — no glyphs or emoji; status is a colored word
- [R03 v0.10.0 list campaign](../umbod-v0-10-0-list-discover/README.md) — origin of `summarize_project`, `needs_you`, the `health` taxonomy and the `project --json` lock this campaign lifts

## Goal
Color every project name in `umbod project` and `umbod list` by the rolled-up topic state, from one shared summary code path, and expose the same `state` in `--json` and `--format llm`.

## Pre-conditions
- [x] Integration branch `claude/project-name-topic-colors-afa7e9` at `d689558`, clean
- [x] Environment contract measured: `cargo metadata --no-deps --format-version 1` workspace_root = `<worktree>/skills/umbod/scripts/umbod`, target_directory = `<that>/target`; `CARGO_TARGET_DIR` unset; local cargo, no mamba env. Each implementer worktree builds at ITS OWN crate path, never the `~/.claude/skills/umbod` symlink
- [x] Baseline at `d689558` (2026-12-01): `cargo test --no-fail-fast` 1470 passed, 2 failed — both `search_reports::tests::human_mode_path_coloured_via_paint_path` (lib + bin harness), red whenever the shell exports `LS_COLORS`. FIXED in this campaign at the PI's request (test-suite sustainability is in scope): see Gotchas "hermetic forced color". After the fix: 1472 passed, 0 failed WITH the PI's `LS_COLORS` set. `cargo clippy --all-targets` exit 0 with 4 distinct pre-existing warnings (`too_many_arguments` shared/mod.rs:150, `needless if-let` markdown.rs:112, `collapsible_match` questions_view.rs:660, `suspicious_open_options` tests/cmd_finish_cycle.rs:1693). `regen_docs --check` passes against a freshly built release binary
- [x] P1 answered (2026-12-01): the PI's real registry holds 6 projects; `umbod list --json` takes 0.01–0.03 s wall. Decision: `project` reuses the walk sequentially; no worker pool

## Success Gates
- ⬜ `cargo test --no-fail-fast` reports 0 `test result: FAILED` and no new compiler warning, at the integration worktree crate path [run]
- ⬜ `cargo clippy --all-targets` reports exactly the 4 baseline warnings, no new one [run]
- ⬜ `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"` passes; `docs/cli.md` examples regenerated, never hand-typed [run]
- ⬜ All `tests/e2e/0*.sh` pass (regression only; this campaign adds no bash scenario) [run]
- ⬜ For the same registry, `umbod project --json` entries and `umbod list --json` rows report the same `state` per name, read from ONE shared summary function [run] [static]
- ⬜ `rg -n "fn summarize_project|count_open\(" src/commands/list.rs src/commands/project.rs` finds no per-command topic scan; the only per-topic QUESTIONS.md parse in the summary path is the single-pass helper [static]
- ⬜ Each guard G1–G5 was seen red under its named mutation (recorded in the leaf reports) [behavioral]
- ⬜ `git diff d689558 -- skills/umbod/scripts/umbod/Cargo.toml skills/umbod/scripts/umbod/CHANGELOG.md` is empty (no version bump, no changelog edit) [run]

## Gotchas
**LOCKED DESIGN (decided with the PI; report a defect rather than redesign).**
**Precedence**, most urgent first: `blocked`/`stalled` (red) > `needs-pi-review` (yellow) > `active` (green) > `pi-reviewed` (cyan) > `paused` (grey) > `closed` (grey). Expressed as ONE `const fn` rank with an `// EXHAUSTIVE:` match; `Blocked` and `Stalled` share the top rank.
**Effective state.** A topic's effective state is `Blocked` when its stored state is `Active` or `PiReviewed` AND it has at least one open HARD question (the derived overlay `show`/`next` render); otherwise its stored state. Soft questions never change the effective state. Legacy stored `blocked` ranks as blocked. `needs-pi-review`/`stalled`/`paused`/`closed` with hard questions keep their stored state (only the two selection-eligible states are overlaid, as in `selection::topic_eligibility`).
**Rollup** over ALL topics including closed (closed only wins when everything is closed). Zero topics, or an unhealthy project (`missing`/`not-a-project`/`unreadable`) → `None` → JSON `null`, grey (`paint_muted`) name.
**Colors** are `state_sgr` in `src/ux/color.rs` — the existing ANSI slots; the terminal theme resolves the hue. No new palette, no raw escape bytes outside `ux::color`.
**Machine output.** `ListRowView` and `ProjectEntryView` each gain `state` (kebab `TopicState` or `null`, key always present). This deliberately lifts the v0.10.0 byte-identical lock on `project --json`; every other key and value of `project --json` stays byte-identical, and `project`'s `path` stays the REGISTERED path as stored, not the resolved one. `--format llm` must show the state as a word.
**Human output** gains no column: the name color carries the state. `(here)` suffix in `list` is kept and painted with the name.
**CONSOLIDATION RULES (the PI's explicit sustainability constraint).** One shared per-project summary module consumed by both `list` and `project` (no copied registry loop, no second health taxonomy). One QUESTIONS.md parse per topic yielding both open and open-hard counts (do not call `count_open` then `count_open_hard`, each re-parses). One painter: `HumanRenderer::render_field` duplicates `ux::color::paint_field` line for line today — make it delegate so the new `Field` arm is written once.
**NO NEW ABORT PATHS.** One bad registry entry never aborts `umbod project` or `umbod list` (exit 0 unless the registry file itself fails to load). An entry whose `resolved_path()` errors becomes an unhealthy summary, not a `?` propagation, in the shared walk.
**Mutating `project` ops** (`--add/--remove/--rename/--reassign`) are untouched: no topic scan, `entries` stays empty.
**NO VERSION BUMP, NO CHANGELOG EDIT.** The PI folds more UX changes into the next version and bumps later. Commit types: `feat` for the user-visible capability, `refactor`/`test`/`docs` otherwise.
**Hermetic forced color.** Tests that force color on use `ColorConfig::forced()` (styling on, no `LS_COLORS` palette), never `detect_for_writer(false, true)`, which reads the ambient `LS_COLORS` and made `search_reports` red on the PI's shell. Only `tests/ux_color.rs` calls the detector on purpose (it tests detection). New guards in this campaign (G4, G5) use `forced()`; gates run WITHOUT `env -u LS_COLORS`.
**`regen_docs` runs a RELEASE binary**: without `--bin` it executes `<crate>/target/release/umbod` as found, which is stale unless rebuilt (at authoring it was the Oct 18 build); with a shared `CARGO_TARGET_DIR` that path does not exist. Every regen gate in this campaign is therefore written `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"`.
**`docs/cli.md` is generated**: `cargo build --release && cargo run --example regen_docs -- --write --bin "${CARGO_TARGET_DIR:-target}/release/umbod"`, then the same with `--check`. Never hand-edit an Examples block.
**`status`/`show` output unchanged** (pinned by `regen_docs --check` and `render_golden`).
**No emoji or glyphs** (`RETIRED_GLYPHS`); annotation vocabulary `// CAST:`, `// EXHAUSTIVE:`, `// BORROW:`, `// INDEX:`, `// EXPLICIT:`.
**TEST PLAN ADJUSTMENT (coordinator, at authoring).** R01 placed guards G2/G3 in `tests/e2e/07_project_discover.sh`. `tests/cmd_list.rs` already spawns the real binary against fixtures built with real `umbod init` + `force_state` (the same consumer scope, without hand-rolled STATUS.md in bash), so G2/G3 strengthen `tests/cmd_list.rs` / `tests/cmd_project.rs` in place instead. Same scope, fewer fixtures, no duplicate scenario.
**UNREACHABLE MUTATION (L2 spec defect, accepted).** `project_wiring` named "propagate `resolved_path()?`" as the abort-path mutation. It cannot fire: `ProjectEntry::resolved_path` only errors when the config dir cannot be resolved, and then `ProjectRegistry::load` has already failed. The abort-path guard was checked with panic mutations in `summarize_entry` instead. The coordinator also ran the two mutations L2 left unexercised: dropping `; state=` in `llm.rs` turned `project::tests::list_view_nonempty_produces_table` red (G5 for project), and `#[serde(skip)]` on `ProjectEntryView.state` turned `cmd_project::json_mode_round_trips_the_view` red.
**INTEGRATION REVIEW (coordinator, after L2).** `list.rs` and `project.rs` contain no `enumerate_topics`, `parse_questions`, `count_open`, `rollup` or `effective_state`; both reach `state` only through `summarize_registry` (list modes) and `summarize_entry` (project show mode).
**VERIFIER OUTCOME (L3, coordinator adjudication).** No implementation bug; all binary outputs matched v0.11.0 apart from the intended `state` additions. Fixed on the integration branch: the show-mode name was muted while the docs said it was state-colored (`fix(project)`, which also routes `paint_state` and `StatedId` through one `paint_in_state` and moves the duplicated `strip_sgr` test helper into `ux::color`); two mutations survived, dropping `closed` in `project` and using the resolved path in `project --json`, and both are now guarded and seen red (`test(list,project)`). Accepted, not changed: (1) "width math on styled length" survived only because the injected mutation shifted every row alike; the real alignment mutation (pad the styled string) is red. (2) Show mode prints `state: -` and LLM tables print `state=none` for no state; `-` is the key-value absent convention, `--json` gives `null`. (3) `(here)` is part of the `StatedId` text, so the single painter colors it with the name by construction; checked by hand under a pty. (4) A corrupt QUESTIONS.md in a closed topic makes the whole project `unreadable` (null, grey): pre-existing in v0.11.0, consistent with surfacing parse errors. (5) `blocked` and `stalled` tie at the top rank and the first topic wins, so JSON can say either for a project holding both; both paint red, and the lock says they share the rank.
**FORMATTING.** `cargo fmt --check` reports diffs in about 100 files this campaign never touched; the crate is not fmt-clean and fmt is not a gate here.

## Status
```mermaid
graph TD
    shared_summary_and_render[Shared Summary And Render]:::done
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
| `shared_summary_and_render.md` | 📄 Leaf Task | ✅ Done |
| `next/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
