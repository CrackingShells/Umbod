# validate + repair commands

**Goal**: Refactor `wkas validate` and `wkas repair` human output onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern — per-topic violations with severity colour (coloured codes/paths via `Field::Severity`/`Field::Path`), replacing the bespoke `report_human()` / `FixSummary::render()` — JSON + exit codes unchanged.
**Pre-conditions**:
- [ ] `show`/`status` leaves done (follow their pattern; `Field::Severity{text,severity}` exists).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `validate --json` (no-fix `{reports, violations, checks_run}` and fix-summary `{reports, fixes_applied, fixes_skipped, dry_run}`) and `repair --json` schemas unchanged; existing validate/repair JSON tests stay green.
- ⬜ Exit-code contract preserved: no-fix with violations exits 1; fix/dry-run exit 0 (the `process::exit(exit_code)` path in `commands/pi/validate.rs` still fires).
- ⬜ validate human: per-topic grouping; violations as severity-coloured lines (code in `c.halted`, path via `Field::Path`); a clean topic shows an `ok`/`(clean)` line; no retired glyph.
- ⬜ repair human: dry-run plan + applied/skipped lines (applied=`Field::Severity` Ok, skipped=Warn); no retired glyph.
- ⬜ `--format llm` terse + uncoloured for both.
- ⬜ The old `report_human()` and `FixSummary::render()` text builders are gone (or reduced to data the views consume); no new `#[allow(...)]`.
**References**: Pattern `src/commands/pi/show.rs`, `src/commands/pi/status.rs`. Handlers `src/commands/pi/validate.rs` + `src/commands/pi/repair.rs`. Rendering currently in `src/validate.rs` (`report_human`, `FixSummary::render`, `render_no_fix_json`, `render_fix_summary_json`) — read these. JSON contracts in the validate/repair test files. Canon `__canons__/wkas-output-ux/` (Ch.1 severity colour, Ch.5 composition).

## Step 1: Views serialised to JSON (validate no-fix, fix-summary, repair)
**Goal**: Typed views as the single model; all JSON shapes byte-identical; exit codes intact.
**Implementation Logic**:
Introduce typed views for the three JSON shapes (no-fix report aggregate, fix summary, repair) `#[derive(Serialize)]` reproducing the current `render_no_fix_json` / `render_fix_summary_json` / repair payloads EXACTLY (`reports[]`, flat `violations[]`, `checks_run`; `fixes_applied[]`, `fixes_skipped[]`, `dry_run`). Emit JSON via serde. Keep the exit-code logic in `commands/pi/validate.rs` (no-fix + any violation → `process::exit(1)`) UNCHANGED. WHY: one source; JSON + exit-code contracts must hold.
**Deliverables**: view structs in `src/commands/pi/validate.rs`/`repair.rs` (or `src/validate.rs`); JSON branches via serde; exit-code path untouched.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model validate/repair outputs as serialisable views`

## Step 2: to_document + render human/llm; drop report_human/FixSummary::render
**Goal**: Build validate + repair human/llm from `Document`s; remove the bespoke text builders.
**Implementation Logic**:
Add `to_document` for each view. validate → a `Section` per topic: violations as lines with the code as `Field::Severity{text:code, severity:Bad}`, the file as `Field::Path`, message plain; a clean topic → `Field::Severity{text:"clean", severity:Ok}` (or an `Empty`). repair → a dry-run plan `Section` (each planned change) + applied lines (`Field::Severity` Ok) / skipped lines (`Field::Severity` Warn). Handlers branch on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer`. Delete `report_human()` and `FixSummary::render()` (move any pure data into the views). Update human tests to canon (per-topic violation/clean lines; no retired glyph) + add `--format llm` tests. WHY: validate/repair join the renderer; severity carried by colour+word per canon.
**Deliverables**: `to_document` impls; 3-way branches in validate.rs + repair.rs; `report_human`/`FixSummary::render` removed; tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render validate/repair via shared renderers`

## Step 3: Lint + dead-code sweep
**Goal**: Clean files/tree.
**Implementation Logic**:
Remove unused helpers in `src/validate.rs` left after the text builders go; resolve clippy WITHOUT adding `#[allow(...)]` (restructure/delete). Confirm full suite green incl. the exit-1 test. WHY: no dead code/warnings/suppressions.
**Deliverables**: cleaned `src/validate.rs`/command files; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead validate/repair render code; lint clean`
