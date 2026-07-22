# Retire wake + auto_flip

**Goal**: Delete `wake` + `auto_flip` + `AutoFlipEvent` + the `status` auto-flip preview; re-home the orphan-cycle advisory into `status`; sweep stale CLI `--help` text.
**Pre-conditions**:
- [ ] `shared_selection_predicate` merged; suite green
**Success Gates**:
- ⬜ `umbod wake --help` exits non-zero (command gone) [run]
- ⬜ no `wake.rs`, `auto_flip`, `AutoFlipEvent`, `preview_next_flips`, or `flip_label` in `src/` [static]
- ⬜ `umbod status` surfaces the cross-topic orphan-cycle advisory (test) [run]
- ⬜ no `umbod wake` string remains in `src/cli.rs` help text [static]
- ⬜ `cargo test --release` and `cargo clippy` green [run]
**References**: [R01 §1b Retire wake + auto_flip + its display surface](/Users/hacker/.claude/plans/serialized-weaving-otter.md) — deletion list and orphan re-home

## Step 1: Delete the `wake` command surface
**Goal**: Remove the command, its dispatch, module, and handler file.
**Implementation Logic**:
Remove `Command::Wake` (`cli.rs:414-421`), the dispatch arm (`main.rs:264`), `pub mod wake` + the `wake(...)` shim (`commands/llm/mod.rs:26,44-53`); delete `src/commands/llm/wake.rs` entirely (WakeView / to_document* / AutoFlipJson). Update the `commit_status_flip` doc comment in `begin_cycle.rs:419-421` to drop the wake reference (`commit_status_flip` stays — still used at `begin_cycle.rs:299`).
**Deliverables**: `src/cli.rs` (no `Wake` variant), `src/main.rs` (no dispatch), `src/commands/llm/mod.rs` (no `wake`), `src/commands/llm/wake.rs` deleted.
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && ! ./target/release/umbod wake --help` (expected: PASS)
**Commit**: `refactor(umbod-wake): remove the wake command`

## Step 2: Delete the `auto_flip` engine and `status` preview
**Goal**: Remove the all-topics mutation engine and its dashboard preview.
**Implementation Logic**:
Delete `state::auto_flip` (`state.rs:1045-1109`) and `enum AutoFlipEvent` (`state.rs:649-680`). Delete `commands/pi/status.rs::preview_next_flips` (`:475-514`), `flip_label` (`:544-560`), the `AutoFlipEvent` import (`:27`), and the `"next-flips"` column (`:134`). Keep `classify_signal`, `count_open_hard_questions`, `read_stall_counter`, `write_status` (used elsewhere).
**Deliverables**: `src/state.rs` (`auto_flip`, `AutoFlipEvent` removed), `src/commands/pi/status.rs` (preview removed).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && ! grep -rq 'auto_flip\|AutoFlipEvent' src && cargo build --release` (expected: PASS)
**Commit**: `refactor(umbod-state): delete auto_flip engine and AutoFlipEvent`

## Step 3: Re-home orphan advisory + sweep CLI help
**Goal**: Preserve the cross-topic orphan advisory; correct stale help strings.
**Implementation Logic**:
Add the cross-topic orphan-cycle advisory (via `cycles::detect_orphan_cycle`) to `umbod status` output so the "latest on-disk cycle is untagged" heads-up is not lost with `wake`. Sweep stale wording in `cli.rs` help/about strings: `Pause` (`:198`), `Next` (`:274-275`, "next selection target"), `Ack` (`:322` — fix to say `→ pi-reviewed`, drop "auto-flips"), `Ask` (`:499,514`, describe derived-blocked display), `InboxAck` (`:540,557,572`, drop the `umbod wake` id source; keep `umbod show`).
**Deliverables**: `src/commands/pi/status.rs` (orphan-advisory lines), `src/cli.rs` (corrected help text).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --release cmd_status && ! grep -q 'umbod wake' src/cli.rs` (expected: PASS)
**Commit**: `feat(umbod-status): surface orphan-cycle advisory; refresh CLI help`
