# Render-Dispatch Consolidation

**Goal**: Extract the 4×-duplicated `--confirm` preview/apply render-dispatch into one `emit_view` helper and retrofit `repair`/`validate` onto it, so `project`/`discover` reuse instead of adding copies 5 & 6.
**Pre-conditions**:
- [ ] Baseline `cargo test` green
**Success Gates**:
- ⬜ One `emit_view` helper exists in `ux/render/`; `repair.rs`/`validate.rs` call it (their inline copies removed) [static]
- ⬜ `cargo test --test cmd_validate` and `cargo test render` pass with byte-identical output [run]
- ⬜ `cargo run --example regen_docs -- --check` green (no output drift into `docs/cli.md`) [run]
**References**: `src/commands/pi/repair.rs:199-248`, `src/commands/pi/validate.rs:437-485` (the 4 copies); `src/ux/render/json.rs:77` (`read_pretty`); `~/.claude/plans/...umbrella.md` §Design 3

## Step 1: Add the `emit_view` helper

**Goal**: Provide one generic view→(mode)→writer dispatch that routes JSON through the canonical entry point.
**Implementation Logic**:
Add `pub(crate) fn emit_view<V: Serialize>(view: &V, doc: impl FnOnce() -> Document, mode: OutputMode, color: &ColorConfig, out: &mut impl Write) -> anyhow::Result<()>` in `src/ux/render/mod.rs` (or a new `src/ux/render/dispatch.rs` re-exported from `mod.rs`). Behavior: `Json` → `write!(out, "{}", JsonRenderer::read_pretty(view)?)` (NOT hand-rolled `to_string_pretty(..).unwrap_or("{}")`); `Human` → `HumanRenderer::new(color).render(&doc())`; `Llm` → `LlmRenderer::new().render(&doc())`. Add a `#[cfg(test)]` test asserting each arm emits the expected renderer's bytes for a small view.
**References**: `src/ux/render/{human,llm,json}.rs` — renderer constructors; `src/cli.rs` `OutputMode`.
**Deliverables**: `src/ux/render/mod.rs` or `dispatch.rs` (`emit_view`, `#[cfg(test)]` test).
**Consistency Checks**: `cargo test render::` (expected: PASS)
**Commit**: `refactor(umbod-render): add emit_view view→mode→writer dispatch helper`

## Step 2: Retrofit `repair.rs`

**Goal**: Replace repair's two inline dispatch copies with `emit_view`, output unchanged.
**Implementation Logic**:
In `run_repair_to_with_mode` (`repair.rs:173-250`) replace both the dry-run and live-apply 3-way `match mode { ... }` blocks with `emit_view(&view, || view.to_document(), mode, color, out)`. Delete the now-dead inline match code. The existing `#[cfg(test)]` output tests (`repair.rs:390+`) must pass unchanged, proving byte parity.
**References**: `src/commands/pi/repair.rs:173-250,390-546`.
**Deliverables**: `src/commands/pi/repair.rs` (dispatch via `emit_view`; two inline copies removed).
**Consistency Checks**: `cargo test --test cmd_validate --test cmd_dashboard repair` (expected: PASS)
**Commit**: `refactor(umbod-render): route repair output through emit_view`

## Step 3: Retrofit `validate.rs` + prove no doc drift

**Goal**: Replace validate's two inline dispatch copies with `emit_view` and confirm docs are unaffected.
**Implementation Logic**:
In `run_validate_to_with_mode` (`validate.rs:423-487`) replace both 3-way match blocks with `emit_view(...)`, deleting the dead code. Run the validate inline/output tests and `regen_docs --check` to confirm `docs/cli.md` examples for `repair`/`validate` did not shift (byte-identical). If any drift appears, treat it as a real defect (report it) rather than regenerating to hide it.
**References**: `src/commands/pi/validate.rs:423-487,493-896`; `examples/regen_docs.rs`.
**Deliverables**: `src/commands/pi/validate.rs` (dispatch via `emit_view`; two inline copies removed).
**Consistency Checks**: `cargo test --test cmd_validate && cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `refactor(umbod-render): route validate output through emit_view`
