# questions command (off Styler)

**Goal**: Migrate the `wkas questions` READ paths (digest + table) off `Styler` onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern; JSON unchanged; `[soft]` tag preserved. The WRITE path (answer success summary via `render_summary`) is OUT OF SCOPE here — the `mutating-summaries` leaf owns it.
**Pre-conditions**:
- [ ] `show`/`log`/`status` leaves done (follow their pattern).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `questions --json` unchanged for BOTH read shapes: digest array `{topic, state, next_decision, latest_cycle, open_questions, stall_message}` and table array `{topic, id, prompt, asked_cycle, answer, status, priority}`; existing questions JSON tests stay green.
- ⬜ Digest human: per-topic grouping with state (hued via `Field::State`), next_decision, open questions list with the `[soft]` tag preserved; no retired glyph.
- ⬜ Table human: header row + `topic / id / prompt / asked / answer` columns via `Block::Table`; `[soft]` preserved; no retired glyph.
- ⬜ `--format llm` terse + uncoloured for both shapes.
- ⬜ `questions.rs` read path no longer imports `commands::pi::style::{Styler, Tier}`. WRITE path (`render_summary`) left exactly as-is.
**References**: Pattern `src/commands/pi/show.rs`, `src/commands/shared/log.rs` (two-shape view). Current handler `src/commands/shared/questions.rs` (read uses `Styler`; write uses `render_summary` — DO NOT TOUCH the write path). JSON contract `tests/cmd_questions.rs`. Canon `__canons__/wkas-output-ux/`.

## Step 1: QuestionsView serialised to JSON (digest + table)
**Goal**: One typed model for the two read shapes; JSON byte-identical.
**Implementation Logic**:
In `src/commands/shared/questions.rs` define `QuestionsView` covering `Digest { rows: Vec<DigestRowView{topic,state,next_decision,latest_cycle,open_questions,stall_message}> }` and `Table { rows: Vec<TableRowView{topic,id,prompt,asked_cycle,answer,status,priority}> }`, `#[derive(Serialize)]` reproducing the current digest/table JSON arrays EXACTLY. Emit the read JSON branch via serde. Leave the WRITE branch (answer → `render_summary`) untouched. WHY: one source for reads; JSON tests must stay green; write path is a separate concern.
**Deliverables**: `src/commands/shared/questions.rs` — `QuestionsView` (+ row view structs), read JSON via serde.
**Consistency Checks**: `cargo test -p wkas --test cmd_questions` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas questions reads as a serialisable view`

## Step 2: to_document + render human/llm; drop Styler from reads
**Goal**: Build digest + table as `Document`s rendered by the shared renderers.
**Implementation Logic**:
Add `to_document(&self) -> Document`. Digest → a `Section` per topic: heading with state (`Field::State`), a `KeyValues`/`Paragraph` for next_decision + stall_message, and a `List` of open questions each `"Q-00X prompt"` with trailing ` [soft]` for soft ones. Table → a `Block::Table` with headers `topic, id, prompt, asked, answer` and `[soft]` tag retained on the prompt or a priority column. Read handler branches on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer`. Remove the `Styler`/`Tier` import from the read path. Keep the WRITE path exactly as-is. Update read human tests to the canon (assert `[soft]` present; no retired glyph) + add a `--format llm` read test. WHY: reads inherit canon styling; write path unchanged.
**Deliverables**: `src/commands/shared/questions.rs` — `to_document`, read 3-way branch, `Styler` removed from reads; tests.
**Consistency Checks**: `cargo test -p wkas --test cmd_questions` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas questions reads via shared renderers; drop Styler`

## Step 3: Lint + dead-code sweep
**Goal**: Clean file/tree.
**Implementation Logic**:
Remove unused helpers from the read path; resolve clippy. No new `#[allow(...)]` suppressions — restructure or delete instead. Confirm full suite green. WHY: leave no dead code/warnings.
**Deliverables**: cleaned `src/commands/shared/questions.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead questions read code; lint clean`
