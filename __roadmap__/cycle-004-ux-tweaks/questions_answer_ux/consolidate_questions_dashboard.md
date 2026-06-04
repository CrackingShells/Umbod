# Consolidate questions dashboard

**Goal**: Collapse `wkas asks` into `wkas questions` with the per-topic digest as the default view; remove the `asks` command (Part A of the approved plan).
**Pre-conditions**:
- [ ] `cargo test --release` green on `main`
- [ ] Part A of the approved plan read (digest-default behavior, files to change)
**Success Gates**:
- ⬜ `wkas asks` is an unknown subcommand `[run]`
- ⬜ bare `wkas questions` renders the per-topic digest (grouping, `next_decision`, stall) `[run]`
- ⬜ `wkas questions --topic X` / `--all` / `--answered` render the flat table `[run]`
- ⬜ `cargo test --release` green; `help_smoke` updated `[run]`
- ⬜ no `wkas asks` references remain in `SKILL.md`, `references/`, `docs/cli.md`, `src/` `[static]`
**References**: [R01 asks.rs](../../../skills/working-async/scripts/wkas/src/commands/pi/asks.rs) — digest logic to relocate; [R02 shared/questions.rs](../../../skills/working-async/scripts/wkas/src/commands/shared/questions.rs) — flat-table handler; [R03 cli.rs](../../../skills/working-async/scripts/wkas/src/cli.rs) — `Asks`/`Questions` variants; [R04 docs/cli.md](../../../skills/working-async/scripts/wkas/docs/cli.md) — §asks (387-416) + §questions (656-693)

## Step 1: Fold the digest renderer into the questions read path
**Goal**: Make `commands/shared/questions.rs` able to render the per-topic digest, defaulting to it when no read filter is set.
**Implementation Logic**:
Relocate `AsksRow`/`build_row`/`render_asks_human`/`render_asks_json` from `commands/pi/asks.rs` into `commands/shared/questions.rs` as `DigestRow`/`build_digest_row`/`render_digest_human`/`render_digest_json`, reusing `cycles::{latest_cycle,cycle_dir_path,validate_handoff}` and `questions::parse_questions` unchanged. In `run_questions_to`, branch on whether any read filter is active: `!all && topic_filter.is_none() && !open && !answered` → digest render; otherwise the existing table render. Keep `--json` working for both shapes.
**Deliverables**: `skills/working-async/scripts/wkas/src/commands/shared/questions.rs` (new `struct DigestRow`, fns `build_digest_row`, `render_digest_human`, `render_digest_json`; read-mode branch in `run_questions_to`).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo build --release 2>&1 | grep -E "^error" | head` (expected: PASS)
**Commit**: `feat(wkas): fold asks digest into questions read mode`

## Step 2: Remove the `asks` command
**Goal**: Delete the now-redundant `asks` subcommand and its handler.
**Implementation Logic**:
Delete `Command::Asks` from `cli.rs` (~153-155); remove its dispatch arm in `main.rs` (line 152); remove `pub mod asks;` and the `pub fn asks` shim from `commands/pi/mod.rs`; delete `src/commands/pi/asks.rs`. Move any still-needed helper (e.g. the `Styler`/`Tier` import pattern) is already present in `questions.rs` from Step 1.
**Deliverables**: `skills/working-async/scripts/wkas/src/cli.rs`, `src/main.rs`, `src/commands/pi/mod.rs` (deletions); `src/commands/pi/asks.rs` removed.
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo run --release -- asks 2>&1 | grep -qiE "unrecognized|unexpected" && echo PASS` (expected: PASS)
**Commit**: `refactor(wkas): remove asks command in favor of questions`

## Step 3: Migrate and extend the read-side tests
**Goal**: Move asks coverage onto the questions entry point and assert both render shapes.
**Implementation Logic**:
In `tests/cmd_asks_next.rs`, migrate the `run_asks_to` assertions to drive the digest through `run_questions_to` (keep the `next` assertions; the file may be renamed to `cmd_questions_next.rs` for clarity). In `tests/cmd_questions.rs`, add `questions_digest_when_no_filter` and `questions_table_when_filtered`. Remove `asks` from `tests/help_smoke.rs`.
**Deliverables**: `skills/working-async/scripts/wkas/tests/cmd_questions.rs` (digest + table tests), `tests/cmd_asks_next.rs` (migrated assertions), `tests/help_smoke.rs` (asks removed).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release --test cmd_questions 2>&1 | grep "test result: ok"` (expected: PASS)
**Commit**: `test(wkas): cover questions digest/table; drop asks tests`

## Step 4: Documentation sweep for the consolidation
**Goal**: Retire `wkas asks` from all prose and document digest-default.
**Implementation Logic**:
In `docs/cli.md` delete the `### wkas asks` section (387-416) and rewrite the read portion of `### wkas questions` (656-693) to describe digest-default + table-when-filtered. Replace `wkas asks` with `wkas questions` in `SKILL.md:41`, `references/wkas-patterns.md` (67-68 prose and quick-ref table 234-235 → one row), `references/folder-spec.md:217`, and `references/cycle-protocol.md:120`. Fix Rust doc comments that mention "wkas asks" (e.g. `questions.rs` count_open docs and the relocated digest code). Also catch the stray prose mention at `docs/cli.md:968` (the grep-zero gate below enforces it regardless).
**Deliverables**: `skills/working-async/scripts/wkas/docs/cli.md`, `skills/working-async/SKILL.md`, `skills/working-async/references/{wkas-patterns,folder-spec,cycle-protocol}.md`, doc-comment edits in `src/`.
**Consistency Checks**: `cd skills/working-async && COLGREP_BYPASS=1 grep -rn "wkas asks" SKILL.md references/ scripts/wkas/docs/ scripts/wkas/src/; test $? -eq 1 && echo PASS` (expected: PASS)
**Commit**: `docs(wkas): retire 'wkas asks', document questions digest default`

## Step 5: Regression sweep
**Goal**: Confirm the whole crate is green and lint-clean after the removal.
**Implementation Logic**:
Run the full suite and clippy; fix any remaining fixture that invoked `wkas asks` or `run_asks_to`. Typically no changes beyond Step 3.
**Deliverables**: any test-fixture adjustments required to keep the suite green (often none).
**Consistency Checks**: `cd skills/working-async/scripts/wkas && cargo test --release 2>&1 | grep "test result: ok" && cargo clippy --all-targets --release -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas): post-consolidation regression sweep`
