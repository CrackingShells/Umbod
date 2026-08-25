# Root Resolution (global args + threading)

**Goal**: Resolve the project root once from `--project`/`--directory` and thread it through every command, replacing the `cwd_project_root()` triple and doctor's `discover(".")` — without changing default behavior.
**Pre-conditions**:
- [ ] `cli_surface` merged: `Cli.directory`/`Cli.project` present; crate compiles
- [ ] `config_registry` merged: `config::ProjectRegistry` available for `--project` lookup
**Success Gates**:
- ⬜ `umbod --directory <p> status` and `umbod --project <n> status` root at the intended path [run]
- ⬜ `--project` overrides `--directory`; unknown `--project` errors listing known names [run]
- ⬜ With no new flag, resolution equals `current_dir()` and the whole pre-existing suite is green unchanged [run]
**References**: `src/main.rs:216-221` (resolve-once site), `src/commands/{pi,llm,shared}/mod.rs` (`cwd_project_root`), `src/commands/doctor.rs:226` (`discover(".")`), `src/validate.rs:874`/`show.rs:529` (explicit-root precedent)

## Step 1: `resolve_project_root`

**Goal**: One resolver that maps the two global flags to an absolute root.
**Implementation Logic**:
Add `fn resolve_project_root(args: &Cli) -> anyhow::Result<PathBuf>` (in `main.rs`, near `dispatch`). Logic: if `args.project` is `Some(name)` → `config::ProjectRegistry::load()?.get(name)` → its path, else an error that lists the known project names; else use `args.directory` (`None` or `Some(".")` → `std::env::current_dir()`, byte-identical to today; a relative dir → joined onto `current_dir()`; an absolute dir → as-is). Unit-test precedence and the current-dir default in isolation.
**References**: `src/commands/pi/mod.rs:49-51` — the exact `current_dir().context(...)` shape to preserve.
**Deliverables**: `src/main.rs` (`resolve_project_root`, `#[cfg(test)]` precedence tests).
**Consistency Checks**: `cargo test resolve_project_root` (expected: PASS)
**Commit**: `feat(umbod-cli): add resolve_project_root from --project/--directory`

## Step 2: Thread the resolved root through dispatch

**Goal**: Resolve once in `dispatch` and pass the root to every handler; delete the cwd triple and doctor's hardcoded `"."`.
**Implementation Logic**:
In `dispatch` (`main.rs:216`), compute `let root = resolve_project_root(&args)?;` alongside `mode`/`color`, and pass `&root` into the `commands::{pi,llm,shared}` shims. Change those three shims to accept `project_root: &Path` instead of calling `cwd_project_root()`, and delete the three `cwd_project_root` helpers. Change `commands::doctor::run` to take `&root` and use `Repository::discover(root)` instead of `discover(".")`. Registry commands (`project`, `discover`) do NOT receive a root. Keep every handler's internal path-joining unchanged.
**References**: `src/commands/{pi,llm,shared}/mod.rs`, `src/commands/doctor.rs:226`, `src/main.rs:223-374`.
**Deliverables**: `src/main.rs` (resolve-once + threaded arms); `src/commands/{pi,llm,shared}/mod.rs` (accept `project_root`, `cwd_project_root` removed); `src/commands/doctor.rs` (root param, `discover(root)`).
**Consistency Checks**: `cargo build && cargo test --test cmd_doctor` (expected: PASS)
**Commit**: `refactor(umbod-cli): thread resolved project root through all commands`

## Step 3: Back-compat + rooting behavior tests

**Goal**: Prove default behavior is unchanged and the new flags root correctly.
**Implementation Logic**:
Add integration coverage (in `tests/`, via `tests/common`): default (no flag) roots at cwd and existing commands behave identically; `--directory <tmp>` roots a command at a sandbox project; `--project <name>` (after seeding a registry under an isolated `UMBOD_CONFIG_DIR`) roots there and overrides a simultaneously-passed `--directory`; unknown `--project` fails with a known-name list. Run the full suite to confirm the back-compat gate.
**References**: `tests/common/mod.rs` — `init_repo_with_main_commit`, `umbod_bin`.
**Deliverables**: `tests/cmd_root_resolution.rs` (default/`--directory`/`--project`/precedence/unknown cases).
**Consistency Checks**: `cargo test` (expected: PASS)
**Commit**: `test(umbod-cli): cover root resolution precedence and back-compat`
