# CLI Surface (cli.rs single owner)

**Goal**: Add the entire clap surface for the project API — global `--directory`/`--project` and the `Project`/`Discover` commands as peers of `doctor` — with compiling stub handlers so depth-2 leaves only fill in behavior.
**Pre-conditions**:
- [ ] `config_registry` and `render_dispatch` merged into the integration branch
**Success Gates**:
- ⬜ `cargo build` compiles the whole crate with stubs [run]
- ⬜ `umbod project --help` shows `--add/--remove/--rename/--reassign/--confirm` (one mode at a time) [run]
- ⬜ `umbod discover --help` shows `<path>`, `--recursive`, `--confirm` [run]
- ⬜ `umbod status` (no new flag) still works unchanged [run]
**References**: `src/cli.rs:88` (Cli), `src/cli.rs:480-504` (`answer` flag group), `src/cli.rs:264-274` (`--confirm`), `src/commands/mod.rs:1-11` (audience doc + peers), `src/main.rs:216-374` (dispatch)

## Step 1: Global `--directory` / `--project`

**Goal**: Add the two global rooting flags to the top-level parser (resolution wired later).
**Implementation Logic**:
Add to `Cli` (`cli.rs:88`) two `#[arg(long, global = true)]` fields: `directory: Option<PathBuf>` (doc: default `.`) and `project: Option<String>`. Do not yet resolve them — `root_resolution` consumes them. Keep `output_mode`/color untouched. Document precedence in the doc comment (`--project` overrides `--directory`).
**References**: `src/cli.rs:88-109` — existing global flags.
**Deliverables**: `src/cli.rs` (`Cli.directory`, `Cli.project` global fields).
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(umbod-cli): add global --directory/--project args`

## Step 2: `Project` and `Discover` command variants

**Goal**: Add the two command variants with their argument shapes and the mutually-exclusive project mode group.
**Implementation Logic**:
Add `Command::Project { name: Option<String>, add: Option<PathBuf>, remove: bool, rename: Option<String>, reassign: Option<PathBuf>, confirm: bool }` with `--add/--remove/--rename/--reassign` all in `#[arg(group = "project_mode")]` (mirroring `answer`'s `answer_mode`, `cli.rs:493-503`) so at most one applies; bare (no mode) = read. Add `Command::Discover { path: PathBuf, recursive: bool, confirm: bool }`. Give both a `next_help_heading = "Projects"` and `about` strings in the existing house style.
**References**: `src/cli.rs:453-504` (`Answer` + group), `src/cli.rs:341-348` (`--confirm`).
**Deliverables**: `src/cli.rs` (`Command::Project`, `Command::Discover` variants + `project_mode` group).
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(umbod-cli): add project and discover command variants`

## Step 3: Peer modules + dispatch stubs

**Goal**: Wire compiling stub handlers as peers of `doctor` so the crate builds and help renders.
**Implementation Logic**:
Add `pub mod project;` and `pub mod discover;` to `src/commands/mod.rs:8-11` and a 5th bullet to its audience doc (`:1-6`) describing config/meta commands. Create `src/commands/project.rs` and `src/commands/discover.rs` each exposing `pub fn run(...) -> anyhow::Result<()>` matching the dispatch signature (accept the parsed args + `mode`/`color`); stub body may build a minimal `Document` (e.g. an `Empty`/`Callout` "not yet implemented") and emit via `emit_view`, or return `Ok(())` — it must compile and not panic. Add the two `main.rs::dispatch` arms (`Command::Project { .. } => commands::project::run(..)`, `Command::Discover { .. } => commands::discover::run(..)`) modeled on `Command::Doctor` (`main.rs:251`). Confirm `--help` output.
**References**: `src/commands/doctor.rs` (peer module shape), `src/main.rs:251`.
**Deliverables**: `src/commands/mod.rs` (peer decls + doc bullet); `src/commands/{project,discover}.rs` (stub `run`); `src/main.rs` (two dispatch arms).
**Consistency Checks**: `cargo build && cargo run -- project --help` (expected: PASS)
**Commit**: `feat(umbod-cli): wire project/discover peer modules and dispatch stubs`
