# log command

**Goal**: Refactor `wkas log` onto the `ShowView` pattern — a `LogView` (single-cycle and index shapes) feeding unchanged JSON, `HumanRenderer`, and `LlmRenderer` — with outcome words and rendered HANDOFF/WORKLOG bodies in human mode.
**Pre-conditions**:
- [ ] `show` + `search-reports` leaves done (follow their `View`→`{serde, to_document, 3-way OutputMode}` pattern in `src/commands/pi/show.rs` / `pi/search_reports.rs`).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `log --json` schema unchanged for BOTH modes: single-cycle `{topic, cycle, handoff, worklog, frontmatter}` and index `{topic, cycles[{cycle, frontmatter, summary}]}`; existing JSON tests stay green.
- ⬜ Human: single-cycle → topic+cycle heading, HANDOFF + WORKLOG as rendered markdown; index → one row per cycle with the outcome as a coloured word (`Field::Outcome`) and the summary; empty → dim `(none)`; no retired glyph.
- ⬜ `--format llm` terse and uncoloured.
- ⬜ Old hand-built `writeln!` markdown blocks and inline `json!` gone.
**References**: Pattern source `src/commands/pi/show.rs`. Current handler `src/commands/shared/log.rs` (note: handler lives under `commands/shared`, shim in `commands/shared/mod.rs`). Canon `__canons__/wkas-output-ux/`.

## Step 1: LogView serialised to JSON (both shapes)
**Goal**: One typed model for the single-cycle and index outputs; JSON byte-stable.
**Implementation Logic**:
In `src/commands/shared/log.rs` define a `LogView` enum/struct covering the two shapes: `Single { topic, cycle, handoff, worklog, frontmatter }` and `Index { topic, cycles: Vec<LogCycleView{ cycle, frontmatter, summary }> }`, `#[derive(Serialize)]` reproducing the current `json!` payloads EXACTLY (frontmatter via the existing `handoff_fm_json` shape: cycle/topic/artifacts/roadmap_refs/next_decision/outcome). Emit the JSON branch via serde. WHY: one source; JSON stays a faithful serde so existing log tests stay green.
**Deliverables**: `src/commands/shared/log.rs` — `LogView` (+ `LogCycleView`), JSON branch via serde.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas log as a serialisable LogView`

## Step 2: to_document + render human/llm; delete old writeln blocks
**Goal**: Derive human + llm from one `Document`; remove bespoke markdown printing.
**Implementation Logic**:
Add `to_document(&self) -> Document`. Single-cycle → title `"<topic> cycle-NNN"`, `Section "HANDOFF"` + `Section "WORKLOG"` as `Block::Markdown` (or `Empty` when absent). Index → title `"<topic> — cycle index (N cycles)"`, a `Table` (or `List`) with columns cycle / outcome / summary where outcome is `Field::Outcome` (coloured word), empty → `Empty("(no cycles yet)")`. Handler branches on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer::new().render(&view.to_document())`. Delete the old `writeln!` markdown blocks. Add human tests (cycle/outcome present; no retired glyph) + a `--format llm` terse test. WHY: human/llm inherit canon styling and outcome colouring.
**Deliverables**: `src/commands/shared/log.rs` — `to_document`, 3-way `OutputMode` branch, old `writeln!` removed; tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas log via shared renderers`

## Step 3: Lint + dead-code sweep
**Goal**: Clean file and tree.
**Implementation Logic**:
Remove now-unused helpers; resolve clippy. Only keep a bool-compat `*_to` wrapper if an integration test actually calls it — do NOT add an `#[allow(dead_code)]` wrapper that no test consumes (delete genuinely-unused functions instead). Confirm full suite green. WHY: avoid masking dead code (a prior leaf's nit).
**Deliverables**: cleaned `src/commands/shared/log.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead log code; lint clean`
