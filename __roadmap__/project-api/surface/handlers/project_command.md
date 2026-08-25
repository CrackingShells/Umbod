# umbod project (registry CRUD)

**Goal**: Implement `umbod project` — list/show/add/remove/rename/reassign over the registry — rendered through the render-from-model pipeline with `--confirm` preview/apply.
**Pre-conditions**:
- [ ] `cli_surface` merged (`Command::Project` + stub `commands/project.rs`)
- [ ] `config_registry` merged (`ProjectRegistry` CRUD); `render_dispatch` merged (`emit_view`)
**Success Gates**:
- ⬜ `umbod project foo --add /p` previews; with `--confirm` it persists and re-reads via `umbod project foo` [run]
- ⬜ `--remove/--rename/--reassign` behave; duplicate add and missing-name mutation are rejected [run]
- ⬜ Preview (present-tense) and applied (past-tense) render the same structure; no retired glyphs; paths use `Field::Path` [run]
**References**: `src/commands/pi/repair.rs:100-160` (`to_document` template), `src/ux/render/doc.rs:187-215` (`Field`), `src/config.rs` (CRUD), `src/ux/render` (`emit_view`)

## Step 1: `ProjectView` + `to_document`

**Goal**: Model the command outcome as a serializable view with a Document rendering.
**Implementation Logic**:
In `commands/project.rs` define a serializable `ProjectView` capturing the operation (list | show | add | remove | rename | reassign), the affected name(s)/path(s), a `dry_run` flag, and for list/show the current entries. `fn to_document(&self) -> Document`: a `Callout` stating the pending/applied action ("would add `foo` → …" vs "added `foo` → …" via a `let verb = if dry_run {"would …"} else {…}` ternary, as `repair.rs:129-146`), plus `KeyValues`/`Table` rows using `Field::Path` for every filesystem path and `Field::Id`/`Field::Plain` for names. Branch on `dry_run` only for verb/severity, never for structure. Inline test asserts no `RETIRED_GLYPHS`.
**References**: `src/commands/pi/repair.rs:100-160`; `src/ux/render/doc.rs:198` (`Field::Path`).
**Deliverables**: `src/commands/project.rs` (`ProjectView`, `to_document`, `#[cfg(test)]` no-glyph test).
**Consistency Checks**: `cargo test project::view` (expected: PASS)
**Commit**: `feat(umbod-project): add ProjectView and to_document rendering`

## Step 2: `run` — CRUD wiring + `--confirm`

**Goal**: Parse the mode, apply the registry op behind `--confirm`, and emit via `emit_view`.
**Implementation Logic**:
Implement `run(name, add, remove, rename, reassign, confirm, mode, color)` replacing the stub. `let dry_run = !confirm;`. Dispatch on the mode flags (clap already guarantees ≤1 via `project_mode`): no mode + no name → list; no mode + name → show; `--add`/`--remove`/`--rename`/`--reassign` → the matching `ProjectRegistry` op. Load the registry; in dry-run build the `ProjectView` preview without saving; when `--confirm`, apply the op and `save()` (atomic) then build the applied view. Emit with `emit_view(&view, || view.to_document(), mode, color, &mut out)`. Map registry errors through the crate error taxonomy (missing/duplicate name → clear message with known names).
**References**: `src/commands/pi/repair.rs:173-250` (dry_run/confirm shape); `src/config.rs` (CRUD, `save`).
**Deliverables**: `src/commands/project.rs` (`run` — list/show/add/remove/rename/reassign + `--confirm` apply via `emit_view`).
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(umbod-project): implement project CRUD run with --confirm preview/apply`

## Step 3: Behavior tests

**Goal**: Lock CRUD behavior and preview/apply parity under an isolated config dir.
**Implementation Logic**:
Add inline `#[cfg(test)]` and/or `tests/cmd_project.rs` (via `tests/common`, `UMBOD_CONFIG_DIR` → tempdir) covering: add persists only under `--confirm`; dry-run leaves the file untouched; duplicate add rejected; rename preserves path; reassign changes only path; remove; list/show output; and that preview vs applied render the same block structure (differing only in verb tense). Assert JSON mode round-trips the view.
**References**: `tests/common/mod.rs`; `src/config.rs` `#[cfg(test)]`.
**Deliverables**: `tests/cmd_project.rs` (CRUD + parity + JSON) and/or `commands/project.rs` inline tests.
**Consistency Checks**: `cargo test project` (expected: PASS)
**Commit**: `test(umbod-project): cover CRUD, --confirm parity, and json output`
