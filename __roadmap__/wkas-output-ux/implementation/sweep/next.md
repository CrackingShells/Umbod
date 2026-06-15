# next command (off Styler)

**Goal**: Migrate `wkas next` off `Styler` onto the `View`→`{serde, to_document, 3-way OutputMode}` pattern, then — as the LAST `Styler` user — DELETE `commands/pi/style.rs` entirely, retiring the legacy styler crate-wide.
**Pre-conditions**:
- [ ] `status` + `questions` leaves done (they already migrated off `Styler`; `next` is the last user).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `next --json` schema unchanged (ranked-candidate array incl. `--explain` trace fields); existing next JSON tests stay green.
- ⬜ Human: ranked candidate list with the winner/state hued via `Field::State`; auto-flip preview lines may use `→`; `--explain` trace preserved; no retired glyph.
- ⬜ `--format llm` terse + uncoloured.
- ⬜ `commands/pi/style.rs` is DELETED and its `mod style;` declaration removed; NO `Styler`/`commands::pi::style`/`style::Tier` reference remains anywhere in the crate (grep clean). This resolves the residual `style.rs` doc-comment defect by removing the file.
**References**: Pattern `src/commands/pi/show.rs`, `src/commands/pi/status.rs` (dashboard sibling). Current handler `src/commands/pi/next.rs` (uses `Styler` with `Tier::Active`/`Tier::Warn`). `commands/pi/style.rs` (to be deleted). JSON contract: `tests/cmd_asks_next.rs`. Canon `__canons__/wkas-output-ux/`.

## Step 1: NextView serialised to JSON
**Goal**: One typed model; `--json` (incl. `--explain`) byte-identical.
**Implementation Logic**:
In `src/commands/pi/next.rs` define `NextView` (the ranked candidates + winner + per-candidate trace fields surfaced under `--explain`) `#[derive(Serialize)]` reproducing the current `json!` payload EXACTLY (field names, order, `--explain` trace shape). Emit the JSON branch via serde. WHY: one source; next JSON tests must stay green.
**Deliverables**: `src/commands/pi/next.rs` — `NextView` (+ candidate/trace row views), JSON branch via serde.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas next as a serialisable NextView`

## Step 2: to_document + render human/llm; drop Styler from next
**Goal**: Build the ranked output as a `Document`; render via shared renderers; remove `Styler` from `next.rs`.
**Implementation Logic**:
Add `to_document(&self) -> Document`: the chosen winner line + a ranked `List`/`Table` of candidates, state hued via `Field::State`, auto-flip predicate previews using `→` where descriptive; under `--explain`, a per-candidate trace section (priority bucket, last-cycle mtime, fired flips, inclusion/exclusion rationale). Handler branches on `OutputMode`: Json→serde; Human→`HumanRenderer::new(color).render(&view.to_document())`; Llm→`LlmRenderer`. Remove the `commands::pi::style::{Styler, Tier}` import and all `styler.paint(...)` calls from `next.rs`. Update human tests to canon (winner/state present; no retired glyph) + add a `--format llm` test. WHY: `next` joins the renderer; this removes the final `Styler` consumer.
**Deliverables**: `src/commands/pi/next.rs` — `to_document`, 3-way branch, `Styler` removed; tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas next via shared renderers; drop Styler`

## Step 3: Delete style.rs and retire Styler crate-wide
**Goal**: Remove the now-unused legacy styler entirely; leave the tree clean.
**Implementation Logic**:
Delete `src/commands/pi/style.rs` and remove its `mod style;` (and any `pub use`) from `src/commands/pi/mod.rs`. Confirm NOTHING references `Styler`, `commands::pi::style`, or that module's `Tier` anywhere in `src/` or `tests/` (grep clean — note the separate `ux::color::Tier` is a DIFFERENT type and stays). Resolve any resulting clippy/dead-code without adding `#[allow(...)]` (restructure/delete instead). Confirm full suite green. WHY: retiring `Styler` removes the second styling system and its stale doc comment at the root, leaving `ux::color` as the single color authority.
**Deliverables**: deleted `src/commands/pi/style.rs`; updated `src/commands/pi/mod.rs`; grep-clean of `Styler`/`pi::style`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): delete legacy Styler module; ux::color is the sole color authority`
