# diff command

**Goal**: Refactor `wkas diff` onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern — coloured `+/-` diff sections in human mode via `Block::Diff`, terse llm, unchanged JSON.
**Pre-conditions**:
- [ ] `show`/`log` leaves done (follow their pattern in `src/commands/pi/show.rs`, `src/commands/shared/log.rs`).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `diff --json` schema unchanged; existing diff JSON tests stay green.
- ⬜ Human: per-file sections with `Block::Diff` (added lines green, removed red); the "no changes" case is a plain/`Empty` line (NOT a `✓` glyph); `→` is allowed; no retired glyph.
- ⬜ `--format llm` terse + uncoloured.
- ⬜ Routes output through a writer + the shared renderers (no bare `println!`).
- ⬜ Old `println!` human blocks and inline `json!` gone.
**References**: Pattern `src/commands/pi/show.rs`. Current handler `src/commands/llm/diff.rs` (uses `println!` directly + a `×`/`✓` glyph in the no-change path). Canon `__canons__/wkas-output-ux/` (Ch.5 diff polarity → `c.active`/`c.halted`).

## Step 1: DiffView serialised to JSON
**Goal**: Typed model; JSON byte-stable; output via a writer not `println!`.
**Implementation Logic**:
In `src/commands/llm/diff.rs` introduce `struct DiffView` (with the per-file diff sections the command computes) `#[derive(Serialize)]` reproducing the current diff `json!` payload EXACTLY. Convert the handler to a writer-aware inner `run_diff_to<W: Write>(…, mode, color, out)` (mirroring `show`/`log`), with the public `run_diff` writing to stdout. Emit the JSON branch via serde. WHY: one source + testable writer; matches sibling commands.
**Deliverables**: `src/commands/llm/diff.rs` — `DiffView`, writer-aware `run_diff_to`, JSON via serde.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas diff as a serialisable view over a writer`

## Step 2: to_document + render human/llm; remove println! and glyphs
**Goal**: Derive human + llm from one `Document`; drop bare prints and retired glyphs.
**Implementation Logic**:
Add `to_document(&self) -> Document`: a header `Paragraph`/heading using `→` (allowed) describing topic + cycle range; one `Section` per changed PI file containing a `Block::Diff` of its hunks; the no-change case → a single `Paragraph`/`Empty` "no PI-file changes between cycle-N and <to>" (replace the old `✓`/`×` glyph entirely). 3-way `OutputMode` branch: Json→serde, Human→HumanRenderer, Llm→LlmRenderer. Delete all `println!` and inline `json!`. Add human test (a `+`/`-` line present; no retired glyph) + llm terse test. WHY: diff polarity becomes canon-coloured; no toy glyphs.
**Deliverables**: `src/commands/llm/diff.rs` — `to_document`, 3-way branch, `println!`/`json!`/glyphs removed; tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas diff via shared renderers; drop glyphs`

## Step 3: Lint + dead-code sweep
**Goal**: Clean file/tree.
**Implementation Logic**:
Remove unused helpers; resolve clippy. Only keep a `*_to` wrapper if a test consumes it (no orphan `#[allow(dead_code)]`). Confirm full suite green. WHY: no dead code/warnings.
**Deliverables**: cleaned `src/commands/llm/diff.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead diff code; lint clean`
