# Render-from-model foundation

**Goal**: Establish the render-from-model plumbing (Document model, color consolidation, `--format`, JsonRenderer) without changing any command's visible output yet.
**Pre-conditions**:
- [ ] `cargo test` is green on `skills/working-async/scripts/wkas/` before starting.
- [ ] R02 canon round-0 exists (`__canons__/wkas-output-ux/`).
**Success Gates**:
- ⬜ `cargo build` + `cargo test` pass; no existing test changes its expected output.
- ⬜ `--format {human|json|llm}` parses; `--json` still works as an alias for `--format json`.
- ⬜ Every command handler receives the resolved `OutputMode` + `ColorConfig`; `main.rs` dispatch is the only place that resolves them.
- ⬜ `ux::color` exposes tier painting + a single isatty-aware `detect`; `Styler` still compiles (deleted later in verification).
**References**: [R01 §Target architecture](../../__reports__/wkas_ux/04-output_ux_architecture_v0.md) — Document model, renderer split, flag surface. Canon: [`__canons__/wkas-output-ux/00-guidelines_v0.md`](../../__canons__/wkas-output-ux/00-guidelines_v0.md) Chapter 2 (output modes).

## Step 1: Document/Block/Field output model
**Goal**: Add the audience-agnostic presentation model that every command will build.
**Implementation Logic**:
Create `src/ux/render/` with `mod.rs` and `doc.rs`. `doc.rs` defines `Document { title: Option<String>, blocks: Vec<Block> }`; `Block` enum covering `Heading{level,text}`, `Section{title,blocks}`, `Paragraph(String)`, `KeyValues(Vec<(String, Field)>)`, `Table{headers:Vec<String>, rows:Vec<Vec<Field>>}`, `List{ordered:bool, items:Vec<String>}`, `Callout{severity:Severity, text:String}`, `Diff{hunks:Vec<DiffLine>}`, `Markdown(String)`, `Empty(String)`. `Field` enum carries semantic type: `State(TopicState)`, `Priority(Priority)`, `Count(u64)`, `Id(String)`, `Path(PathBuf)`, `Outcome(String)`, `Plain(String)`. `Severity` enum: `Ok|Warn|Bad|Info`. Add a small builder API (e.g. `Document::new`, `.push(block)`). WHY: this is the single source of truth all three renderers consume; semantic `Field`/`Severity` lets renderers apply canon tokens without re-deciding meaning. No rendering logic here — pure data.
**Deliverables**: `src/ux/render/mod.rs` (declares `doc`, re-exports), `src/ux/render/doc.rs` (`Document`, `Block`, `Field`, `Severity`, builder fns); `src/ux/mod.rs` updated to declare `pub mod render;`. Unit test `doc.rs::tests` constructing a `Document` with a `Table` + `KeyValues`.
**Consistency Checks**: `cargo test -p wkas render::doc` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add Document/Block/Field output model`

## Step 2: Consolidate color decision + tier painting in ux::color
**Goal**: Make `ux::color` the single color authority with tier semantics, isatty-aware.
**Implementation Logic**:
In `src/ux/color.rs` add a `Tier` enum mirroring `commands/pi/style.rs::Tier` (`Active|Warn|Bad|Muted|Plain`) and a `ColorConfig::paint_tier(&self, Tier, &str) -> String` using the canon SGR roles (green32/yellow33/red31/grey90/plain). Keep existing `paint_state`/`paint_path`. Confirm `detect(global_no_color)` already honors `--no-color`→`NO_COLOR`→isatty (it does) and document it as the single decision entry. Do NOT delete `Styler` yet (its 3 consumers migrate during the sweep; deletion is a verification-node task). WHY: removes the second styling brain over time and gives renderers one painter that respects piping (fixes the `status > file` raw-ANSI bug once consumers migrate).
**Deliverables**: `src/ux/color.rs` — `enum Tier`, `ColorConfig::paint_tier`; unit test asserting `paint_tier(Tier::Active, "active")` wraps in `\x1b[32m…\x1b[0m` when enabled and is bare when disabled.
**Consistency Checks**: `cargo test -p wkas color::` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add tier painting to ux::color as the single color authority`

## Step 3: Add --format flag and OutputMode
**Goal**: Introduce the output-mode surface, with `--json` as a back-compat alias.
**Implementation Logic**:
In `src/cli.rs` add a global `--format` arg of a new `clap::ValueEnum` `OutputFormat { Human, Json, Llm }` defaulting to `Human`, alongside the existing `--json`/`--no-color`. Add an `OutputMode` (re-use `OutputFormat` or a resolved enum) and a resolver: if `--json` is set OR `--format json`, mode is `Json`; else the `--format` value. Surface a helper on `Cli` (e.g. `fn output_mode(&self) -> OutputMode`). WHY: one resolved mode threads everywhere; `--json` must keep working because tests and the LLM cookbook depend on it.
**Deliverables**: `src/cli.rs` — `enum OutputFormat` (ValueEnum), `--format` field on `Cli`, `Cli::output_mode()`; unit/integration check that `--json` and `--format json` both resolve to `OutputMode::Json`.
**Consistency Checks**: `cargo run -p wkas -- --help` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add --format flag and OutputMode resolution`

## Step 4: Thread OutputMode + ColorConfig to every handler
**Goal**: Concentrate all dispatch/signature churn here so the per-command sweep stays conflict-free.
**Implementation Logic**:
In `src/main.rs::dispatch`, resolve `OutputMode` + build `ColorConfig` once and pass both into every `commands::*` handler call. Update each handler signature in `commands/` to accept them (handlers keep today's behavior: `Json` mode → existing JSON path; `Human`/`Llm` → existing human path for now — `Llm` falls back to human until each sweep leaf implements it). Where a handler already took `json: bool`/`no_color: bool`, derive those from the new params to minimize body churn. WHY: the 11 sweep leaves must not all edit `main.rs`'s match arms; doing it once here removes that contention and lands the `--no-color`-everywhere + isatty fix uniformly. Keep visible output identical — this is a signature/plumbing refactor, not a rendering change.
**Deliverables**: `src/main.rs` (dispatch resolves + passes `OutputMode`+`ColorConfig` to all arms); every `commands/pi/*.rs`, `commands/shared/*.rs`, `commands/llm/*.rs` handler entry signature updated to accept them.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): thread OutputMode and ColorConfig to all handlers`

## Step 5: JsonRenderer envelope wrapper
**Goal**: Give the JSON face a single entry that preserves the locked envelope/schema rules.
**Implementation Logic**:
Add `src/ux/render/json.rs` with a `JsonRenderer` that wraps the existing `ux::json` helpers: a function to emit a mutating-command success envelope as a single compact line and a function to emit a read payload pretty-printed — both color-free. This does not change output; it centralizes the rule "envelopes single-line, reads pretty, never coloured" so sweep leaves call one place. WHY: prevents each sweep leaf from re-deriving JSON formatting and keeps the schema contract in one spot. Re-export from `render/mod.rs`.
**Deliverables**: `src/ux/render/json.rs` (`JsonRenderer` with `envelope_line` + `read_pretty` style helpers delegating to `ux::json`); `render/mod.rs` re-export; unit test that an envelope renders single-line and contains no `\x1b`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add JsonRenderer envelope wrapper`
