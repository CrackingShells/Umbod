# Config + Registry Foundation

**Goal**: Add the `~/.config/umbod/projects.toml` registry (`ProjectRegistry` + CRUD), a shared `write_atomic`, and promote slug validation — the persisted-contract foundation the rest of the campaign reads.
**Pre-conditions**:
- [ ] Baseline `cargo test` green; worktree crate confirmed (not the `~/.claude` symlink)
**Success Gates**:
- ⬜ `cargo test config::` and `cargo test fs_util::` pass [run]
- ⬜ A round-tripped registry re-reads identically; missing file loads as empty (not an error) [run]
- ⬜ `add` rejects a duplicate name; `remove`/`rename`/`reassign` reject a missing name; each error lists known names [run]
- ⬜ No 4th atomic-write copy and no 2nd slug regex introduced (both reuse a single shared symbol) [static]
**References**: `~/.claude/plans/this-is-a-session-imperative-umbrella.md` §Design 1 — config/registry design; `src/state.rs:457-518` (write recipe), `src/commands/pi/init.rs:73,245` (slug), `src/matcher.rs` (string-shape home)

## Step 1: Add deps + shared `write_atomic`

**Goal**: Introduce `toml`/`dirs` deps and a single crate-visible atomic-write helper extracted from the existing `write_status` recipe.
**Implementation Logic**:
Add `toml = "0.8"` and `dirs = "5"` to `Cargo.toml` `[dependencies]`. Create `src/fs_util.rs` with `pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()>` whose body mirrors `state.rs:474-517` exactly: derive a sibling temp path from `file_name()`/`parent()`, `File::create` + `write_all` + `sync_all`, then `fs::rename` over the target. Register `mod fs_util;` in `src/lib.rs` (and `src/main.rs` if it declares modules independently). Do NOT hand-roll a variant — this is the one shared copy. Add a `#[cfg(test)]` round-trip test (write then read-back equals input; overwrite replaces).
**References**: `src/state.rs:474-517` — the recipe to extract; `src/gitignore.rs:233` — the other private copy (leave as noted debt).
**Deliverables**: `Cargo.toml` (+`toml`,+`dirs`); `src/fs_util.rs` (`write_atomic`, `#[cfg(test)] mod tests`); `src/lib.rs` (`mod fs_util;`).
**Consistency Checks**: `cargo test fs_util::` (expected: PASS)
**Commit**: `feat(umbod-config): add toml/dirs deps and shared fs_util::write_atomic`

## Step 2: Promote slug validation to `matcher.rs`

**Goal**: Make the crate's single slug validator reusable for project names without a second regex.
**Implementation Logic**:
Move `SLUG_PATTERN` (`init.rs:73`) and `fn validate_slug` (`init.rs:245`) into `src/matcher.rs` as `pub(crate) const SLUG_PATTERN` / `pub(crate) fn validate_slug`, preserving the exact `"invalid ... must match ..."` error shape. Update `init.rs` to call `matcher::validate_slug` (delete its private copies) so existing behavior is unchanged. Keep the error wording identical so `cmd_init.rs` tests stay green.
**References**: `src/commands/pi/init.rs:73,245-255`; `src/matcher.rs` — hosts `canonicalize_q_id`, `glob_to_anchored_regex`.
**Deliverables**: `src/matcher.rs` (`pub(crate) const SLUG_PATTERN`, `pub(crate) fn validate_slug`); `src/commands/pi/init.rs` (calls `matcher::validate_slug`, private copies removed).
**Consistency Checks**: `cargo test --test cmd_init` (expected: PASS)
**Commit**: `refactor(umbod-config): promote SLUG_PATTERN/validate_slug to matcher`

## Step 3: Config-dir resolution + registry load/save

**Goal**: Resolve the config dir (override → XDG → HOME) and load/save `projects.toml`.
**Implementation Logic**:
Create `src/config.rs`. `pub(crate) fn config_dir() -> Result<PathBuf>` resolving in order: `$UMBOD_CONFIG_DIR` (verbatim), else `$XDG_CONFIG_HOME/umbod`, else `dirs::home_dir()?/.config/umbod` (NOT the macOS-native dir). `pub(crate) struct ProjectRegistry` wrapping a `BTreeMap<String, ProjectEntry>` where `ProjectEntry { path: PathBuf }`, `#[derive(Serialize, Deserialize)]` mapping to `[projects.<name>] path=...`. `load()` reads `config_dir()/projects.toml` → parse via `toml`; a missing file returns an **empty** registry (not an error). `save()` serializes with `toml::to_string_pretty`, creates `config_dir()` if absent, and writes via `fs_util::write_atomic`. Register `mod config;` in `lib.rs`.
**References**: `src/integration/roadmap.rs:83` — raw HOME read (do NOT imitate; use `dirs` + XDG).
**Deliverables**: `src/config.rs` (`config_dir`, `ProjectRegistry`, `ProjectEntry`, `load`, `save`); `src/lib.rs` (`mod config;`).
**Consistency Checks**: `cargo test config::load_save` (expected: PASS)
**Commit**: `feat(umbod-config): add config dir resolution and projects.toml load/save`

## Step 4: Registry CRUD operations

**Goal**: Pure CRUD over the registry with reused name validation and known-name error listing.
**Implementation Logic**:
On `ProjectRegistry` add methods: `add(name, path)` (validates name via `matcher::validate_slug`; errors if name exists), `remove(name)`, `rename(old, new)` (validates `new`; preserves path), `reassign(name, path)`, `get(name) -> Option<&ProjectEntry>`, `list() -> impl Iterator`. `remove`/`rename`/`reassign` error when the name is missing; the error message lists the currently known names (sorted). Paths stored as given, absolutized via `PathBuf` join off an absolute base only when relative (no `canonicalize`). Use a typed error in the crate's `thiserror` style (extend `UmbodError` or a module error mapped into it).
**References**: `src/ux/error.rs` — `UmbodError` taxonomy; `src/matcher.rs` — `validate_slug`.
**Deliverables**: `src/config.rs` (`ProjectRegistry::{add,remove,rename,reassign,get,list}`, `ConfigError` or `UmbodError` arm).
**Consistency Checks**: `cargo test config::crud` (expected: PASS)
**Commit**: `feat(umbod-config): add ProjectRegistry CRUD with name validation`

## Step 5: Registry unit-test hardening

**Goal**: Lock the persisted-contract edge cases with inline tests under an isolated config dir.
**Implementation Logic**:
Add `#[cfg(test)]` tests (using `UMBOD_CONFIG_DIR` pointed at a `tempfile::tempdir`, never real `~/.config`) covering: resolution precedence (override wins over XDG wins over HOME); TOML round-trip stability (`load(save(r)) == r`); missing-file → empty; duplicate `add` rejected; missing-name `remove`/`rename`/`reassign` rejected with known-name list; `rename` preserves path; `reassign` changes only path. Guard against env-var cross-test bleed (serialize env mutation or use a helper that sets/reads the override deterministically).
**References**: `src/state.rs` `#[cfg(test)]` blocks — inline-test idiom.
**Deliverables**: `src/config.rs` (`#[cfg(test)] mod tests` — resolution, round-trip, CRUD, isolation cases).
**Consistency Checks**: `cargo test config::` (expected: PASS)
**Commit**: `test(umbod-config): cover registry resolution, round-trip, and CRUD edges`
