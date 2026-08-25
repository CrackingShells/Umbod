# umbod discover (filesystem scan)

**Goal**: Implement `umbod discover <path> [--recursive]` — scan for umbod projects (dirs containing `__threads__/`), preview, and batch-register under `--confirm`, reusing the same predicate umbod already gates on.
**Pre-conditions**:
- [ ] `cli_surface` merged (`Command::Discover` + stub `commands/discover.rs`)
- [ ] `config_registry` merged (`ProjectRegistry`); `render_dispatch` merged (`emit_view`)
**Success Gates**:
- ⬜ Non-recursive scans immediate children; `--recursive` walks the subtree; only `__threads__/`-bearing dirs match [run]
- ⬜ Auto-name = directory basename; a name colliding with an existing registry entry is skipped with a warning in the preview [run]
- ⬜ Registration happens only under `--confirm`; no 16th `"__threads__"` literal introduced (uses `THREADS_DIR`) [static]
**References**: `src/topics.rs:155-200` (`enumerate_topics`, the `__threads__` gate at :156-161), `src/validate.rs:873` (why strict enumeration is not the predicate), `walkdir` crate

## Step 1: `THREADS_DIR` const + project predicate

**Goal**: Promote the folder-protocol literal and expose the cheap, correct project check.
**Implementation Logic**:
Add `pub const THREADS_DIR: &str = "__threads__";` to `src/topics.rs` (the module that owns the concept) and use it at the existing `enumerate_topics` gate. Add `pub(crate) fn is_umbod_project(dir: &Path) -> bool { dir.join(THREADS_DIR).is_dir() }`. Do NOT use `enumerate_topics(dir).is_ok()` as the predicate — it is strict (parses every `STATUS.md`) and yields false negatives on one bad topic (why `validate_project` falls back to a lenient check). New `discover` code must reference `THREADS_DIR`, not a bare literal.
**References**: `src/topics.rs:156-161`; `src/validate.rs:873-935`.
**Deliverables**: `src/topics.rs` (`pub const THREADS_DIR`, `pub(crate) fn is_umbod_project`, gate uses the const).
**Consistency Checks**: `cargo test topics::is_umbod_project` (expected: PASS)
**Commit**: `refactor(umbod-discover): add THREADS_DIR const and is_umbod_project predicate`

## Step 2: Scan + `DiscoverView`

**Goal**: Walk the path, collect candidates with basenames, flag collisions, and model the outcome.
**Implementation Logic**:
In `commands/discover.rs`, implement the scan: with `--recursive` use `walkdir` over the whole subtree; without, only immediate children of `<path>` (and `<path>` itself). Keep dirs where `topics::is_umbod_project(dir)`. For each, auto-name = the directory's file name (basename). Load the current registry; mark a candidate whose name already exists (or whose path is already registered) as a **skip** with a reason. Build a serializable `DiscoverView { candidates: Vec<{name, path, action: Add|SkipCollision}>, dry_run }` and `to_document()` rendering a `Table`/`Section` with `Field::Path` per row and the skip reason as a `Severity::Warn` word — never a glyph.
**References**: `src/ux/render/doc.rs` (`Table`, `Field::Path`, `Severity`); `walkdir` docs.
**Deliverables**: `src/commands/discover.rs` (`scan`, `DiscoverView`, `to_document`).
**Consistency Checks**: `cargo test discover::view` (expected: PASS)
**Commit**: `feat(umbod-discover): scan for projects and model DiscoverView`

## Step 3: `run` — `--confirm` batch register + tests

**Goal**: Preview by default; register non-skipped candidates under `--confirm`; cover the behavior.
**Implementation Logic**:
Implement `run(path, recursive, confirm, mode, color)`: `let dry_run = !confirm;`. Scan; in dry-run emit the preview via `emit_view` without saving; under `--confirm` `add` every non-collision candidate to the registry and `save()` once (atomic), then emit the applied view. Add `tests/cmd_discover.rs` (via `tests/common`, isolated `UMBOD_CONFIG_DIR`): a fixture tree with two `__threads__/` dirs + one plain dir + one name-colliding dir; assert non-recursive vs `--recursive` candidate sets, collision skip, and that registration only occurs with `--confirm`.
**References**: `src/ux/render` (`emit_view`); `tests/common/mod.rs`.
**Deliverables**: `src/commands/discover.rs` (`run`); `tests/cmd_discover.rs` (scan/recursive/collision/confirm cases).
**Consistency Checks**: `cargo test discover` (expected: PASS)
**Commit**: `feat(umbod-discover): implement discover run with --confirm batch register`
