# status command (off Styler)

**Goal**: Migrate `wkas status` off the legacy `Styler` onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern — table via `Block::Table`, state column hued, stall/escalation as coloured WORDS (retiring the `⚠`/`✗` glyphs per the canon), JSON unchanged.
**Pre-conditions**:
- [ ] `show`/`log`/`diff`/`wake` leaves done (follow their pattern).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `status --json` schema unchanged (fields `topic, slug, state, priority, last_outcome, open_questions, escalated, age_days, stall_counter, stall_threshold, next_flips`, plus `frontmatter` under `--detailed`); existing dashboard JSON tests stay green.
- ⬜ Human dashboard rendered via `HumanRenderer` (no `Styler`): one row per topic, the `state` column hued via `Field::State`, stall shown as a coloured word (`near-stall` at threshold-1, `stalled` at threshold) NOT `⚠`/`✗`, escalated as a coloured word.
- ⬜ Test-locked glyph assertions in `tests/cmd_dashboard.rs` updated from `⚠`/`✗` to the canon words (per the ratified round-0 decision); add a no-retired-glyph assertion.
- ⬜ `--format llm` terse + uncoloured.
- ⬜ `status.rs` no longer imports `commands::pi::style::{Styler, Tier}`.
**References**: Pattern `src/commands/pi/show.rs`. Current handler `src/commands/pi/status.rs` (uses `Styler`, `display_padded`, stall `⚠`/`✗`). JSON contract `tests/cmd_dashboard.rs`. Canon `__canons__/wkas-output-ux/` (Ch.1 colour, Ch.5 tables; stall is ordinal → word+count, never a glyph or hue gradient).

## Step 1: StatusView serialised to JSON
**Goal**: Make a typed view the model; keep `--json` (incl. `--detailed`) byte-identical.
**Implementation Logic**:
In `src/commands/pi/status.rs` define `struct StatusView { rows: Vec<StatusRowView>, detailed: bool }` (or serialize the existing `StatusRow`s) with `#[derive(Serialize)]` reproducing the current dashboard JSON EXACTLY: the dual `topic`+`slug`, `state`, `priority`, `last_outcome`, `open_questions`, `escalated`, `age_days`, `stall_counter`, `stall_threshold`, `next_flips`, and the optional `frontmatter` block under `--detailed`. Emit JSON via serde. WHY: one source; dashboard JSON tests must stay green.
**Deliverables**: `src/commands/pi/status.rs` — `StatusView`/`StatusRowView`, JSON branch via serde (replacing `render_status_json`).
**Consistency Checks**: `cargo test -p wkas --test cmd_dashboard` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas status as a serialisable StatusView`

## Step 2: to_document with a Table; render human/llm; drop Styler
**Goal**: Build the dashboard as a `Document` Table and render via the shared renderers.
**Implementation Logic**:
Add `to_document(&self) -> Document`: a `Block::Table` with the existing columns (topic, state, priority, last-outcome, open-Qs, escalated, age, stall, next-flips). Cells use semantic `Field`: state→`Field::State` (hued via `paint_state`), priority→`Field::Priority`, counts→`Field::Count`/`Plain`, escalated→a coloured word (`yes` in halted/`no` plain), stall→a coloured WORD form: `"<c>/<t>"` plain when calm, `"<c>/<t> near-stall"` (attention) at threshold-1, `"<c>/<t> stalled"` (halted) at threshold — NO `⚠`/`✗`. Handler branches on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer`. Remove the `Styler`/`Tier` imports and the bespoke `render_status_human`/`display_padded`/`stall_repr`/`stall_tier` once superseded (HumanRenderer owns padding now). WHY: one renderer; stall pressure is ordinal → carried by word+count, not a glyph (canon Ch.1 forbids hue-for-ranking / glyph).
**Deliverables**: `src/commands/pi/status.rs` — `to_document`, 3-way branch, `Styler` removed; column header text preserved where a test checks it.
**Consistency Checks**: `cargo test -p wkas --test cmd_dashboard` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas status via shared renderers; drop Styler`

## Step 3: Update glyph assertions + lint
**Goal**: Align tests to the canon and leave the tree clean.
**Implementation Logic**:
Update `tests/cmd_dashboard.rs` assertions that currently require `⚠`/`✗` for the near-stall/stalled rows to require the canon coloured words (`near-stall`, `stalled`) instead; add an assertion that no retired glyph (`✓ ✗ ⚠ ⏸ 🔒`) appears. Add a `--format llm` terse/uncoloured assertion. Resolve clippy; confirm full suite green (no other command regressed). WHY: the round-0 canon retired those glyphs; this is the agreed lock-step test update.
**Deliverables**: `tests/cmd_dashboard.rs` updated assertions (+ llm); clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `test(wkas-output-ux): align status dashboard assertions to the canon`
