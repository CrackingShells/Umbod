# wake command

**Goal**: Refactor `wkas wake` OUTPUT onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern — fixing the non-canonical `×` glyph in human mode — WITHOUT touching the topic-selection / auto-flip / manifest-writing logic.
**Pre-conditions**:
- [ ] `show`/`log`/`diff` leaves done (follow their pattern).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `wake --json` schema BYTE-STABLE — this is the agent's manifest contract (chosen/topic, branch, `manifest_paths` IN ORDER, `inbox` entries with 64-char ids, `auto_flips_applied`). Every existing wake JSON test passes unchanged.
- ⬜ Selection, auto-flip, snapshot, and manifest-writing behaviour is UNCHANGED (only rendering changes). `--dry-run` still skips writes.
- ⬜ Human: selection block (`→` allowed) with branch + ordered manifest list + auto-flips; the no-eligible-topic case is a plain word line (NOT `×` U+00D7, NOT a retired glyph).
- ⬜ `--format llm` terse + uncoloured.
- ⬜ Old `println!` human blocks gone (output via a writer + renderers).
**References**: Pattern `src/commands/pi/show.rs`, `src/commands/llm/diff.rs` (sibling LLM command just refactored). Current handler `src/commands/llm/wake.rs` (uses `println!` + a `×`/`→` in human path). LLM cookbook contract: `wake --json` manifest order. Canon `__canons__/wkas-output-ux/`.

## Step 1: WakeView serialised to JSON; output via a writer
**Goal**: Typed model; JSON byte-stable; writer-aware output. Do NOT touch selection/mutation.
**Implementation Logic**:
In `src/commands/llm/wake.rs` introduce `struct WakeView` capturing exactly what the JSON currently emits (the existing `WakeOutput`/`AutoFlipJson` structures — rename/wrap, keep field names + order identical). The selection + auto-flip + manifest computation stays as-is; only the *emission* changes: build `WakeView` from the result, and for the JSON branch serialise it (preserving `manifest_paths` ordering and `inbox` id fidelity). Convert the human emission to a writer-aware `run_wake_to<W: Write>(…, mode, color, out)` with `run_wake` writing stdout. WHY: the agent parses this JSON; it must not shift. Keeping selection logic untouched de-risks the change.
**Deliverables**: `src/commands/llm/wake.rs` — `WakeView` (serde matches current JSON exactly), writer-aware `run_wake_to`, JSON via serde.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas wake output as a serialisable view`

## Step 2: to_document + render human/llm; drop println! and the × glyph
**Goal**: Derive human + llm from one `Document`; remove bare prints and the `×`.
**Implementation Logic**:
Add `to_document(&self) -> Document`. Selected case → title/heading with `→` (allowed) "wake selected topic: <slug>", `KeyValues` (branch), a `List` "manifest (read in order)" of the manifest paths (as `Field::Path`), and a `List`/section of auto-flips. No-eligible case → a plain `Paragraph` "no eligible topic for wake (result=…)" (replace the `×` U+00D7 entirely). 3-way `OutputMode` branch: Json→serde, Human→HumanRenderer, Llm→LlmRenderer. Delete `println!`. Add human test (selected topic + manifest line present; no `×`; no retired glyph) + a `--format llm` terse test. Keep the JSON path as the agent contract. WHY: human gets canon styling; the toy `×` is gone.
**Deliverables**: `src/commands/llm/wake.rs` — `to_document`, 3-way branch, `println!`/`×` removed; tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas wake via shared renderers; drop the × glyph`

## Step 3: Lint + dead-code sweep
**Goal**: Clean file/tree.
**Implementation Logic**:
Remove unused helpers; resolve clippy. Only keep a `*_to` wrapper if a test consumes it (no orphan `#[allow(dead_code)]`). Confirm full suite green and that the wake JSON contract tests pass. WHY: no dead code/warnings; protect the agent contract.
**Deliverables**: cleaned `src/commands/llm/wake.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead wake code; lint clean`
