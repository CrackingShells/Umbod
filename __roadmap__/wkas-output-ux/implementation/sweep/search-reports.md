# search-reports command

**Goal**: Refactor `wkas search-reports` onto the `ShowView` pattern — one `SearchReportsView` feeding unchanged JSON, `HumanRenderer`, and `LlmRenderer` — with coloured paths and grouped, highlighted matches in human mode.
**Pre-conditions**:
- [ ] `show` leaf done (follow its `View`→`{serde, to_document, 3-way OutputMode}` pattern, documented at the top of `src/commands/pi/show.rs`).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `search-reports --json` schema unchanged (array of `{path, topic, name_segment, matches[{line,text}]}`); any existing JSON test stays green.
- ⬜ Human mode: each file is a section with its path coloured (`paint_path`), a `topic=/name=` meta line (dim), and matching lines as `N: text`; the empty-result case is a dim `(none)`/"no matches" line; no retired glyph.
- ⬜ `--format llm` is terse and uncoloured via `LlmRenderer`.
- ⬜ Old hand-built `writeln!` human loop and inline `json!` are gone.
**References**: Pattern source `src/commands/pi/show.rs` (`ShowView`/`to_document`/3-way branch). Current handler `src/commands/pi/search_reports.rs`. Canon `__canons__/wkas-output-ux/` (Ch.5 composition; `c.path` role).

## Step 1: SearchReportsView serialised to JSON
**Goal**: Make a typed view the single model; keep the `--json` array byte-identical.
**Implementation Logic**:
In `src/commands/pi/search_reports.rs` define `struct SearchReportsView { hits: Vec<FileHitView> }` (or serialize the existing `Vec<FileHit>` directly) with `#[derive(Serialize)]` reproducing the current JSON array exactly: each element `{ path, topic, name_segment, matches: [{ line, text }] }`. Emit the JSON branch via serde, not the inline `json!`. WHY: one source; JSON must stay a faithful serde so any existing consumer/test is unaffected.
**Deliverables**: `src/commands/pi/search_reports.rs` — `SearchReportsView`/`FileHitView`/`MatchLineView` (or serde on existing structs); JSON branch via serde.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model search-reports as a serialisable view`

## Step 2: to_document + render human/llm; delete old writeln loop
**Goal**: Derive human + llm from one `Document`; remove the bespoke print loop.
**Implementation Logic**:
Add `to_document(&self) -> Document`: a `Section` per file hit — heading carries the file path as `Field::Path` (rendered via `paint_path`), a dim meta line `topic=… name=…`, and the matches as lines `N: text` (a `List` or paragraph block). Empty result → a single `Empty`/`Paragraph` "no matches for `<query>`". Handler branches on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer::new().render(&view.to_document())`. Delete the old `writeln!` human loop. Add/keep a human test asserting a path + a match line appear and no retired glyph; add a `--format llm` assertion. WHY: human/llm now derive from the model and inherit canon styling (coloured paths).
**Deliverables**: `src/commands/pi/search_reports.rs` — `to_document`, 3-way `OutputMode` branch, old loop removed; tests for human path/match presence + llm terse mode.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render search-reports via shared renderers`

## Step 3: Lint + dead-code sweep
**Goal**: Clean file and tree.
**Implementation Logic**:
Remove now-unused helpers; resolve clippy warnings; confirm full suite green (no other command regressed). WHY: leave no dead code or warnings.
**Deliverables**: cleaned `src/commands/pi/search_reports.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead search-reports code; lint clean`
