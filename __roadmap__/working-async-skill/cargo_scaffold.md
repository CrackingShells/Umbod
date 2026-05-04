# Cargo scaffold and CLI parser stub

**Goal**: Create the Rust workspace at `skills/working-async/scripts/wkas/` with a clap-based CLI parser stub that recognizes all 16 subcommands and dispatches to placeholder handlers.
**Pre-conditions**:
- [ ] Branch `task/cargo-scaffold` created from `milestone/working-async-skill`
- [ ] Rust toolchain available (`cargo --version`)
**Success Gates**:
- ✅ `cd skills/working-async/scripts/wkas && cargo build --release` succeeds with no warnings
- ✅ `wkas --help` lists all 16 subcommands grouped by audience (PI / LLM / Shared)
- ✅ `wkas <subcommand> --help` works for every subcommand and prints role-tagged help
- ✅ `wkas --version` returns a semver string
**References**: [R01 §wkas CLI](../../../.claude/plans/yeah-but-i-told-sequential-whale.md) — Authoritative command list with role tagging.

---

## Step 1: Initialize Rust workspace

**Goal**: Create the Cargo project with module skeletons and a clap-driven main.

**Implementation Logic**:
1. `cargo init --bin skills/working-async/scripts/wkas` (or write `Cargo.toml` + `src/main.rs` directly)
2. Add dependencies in `Cargo.toml`: `clap = { version = "4", features = ["derive"] }`, `serde = { version = "1", features = ["derive"] }`, `serde_yaml = "0.9"`, `anyhow = "1"`, `thiserror = "1"`, `git2 = "0.18"`, `sha2 = "0.10"`, `chrono = { version = "0.4", features = ["serde"] }`, `walkdir = "2"`, `regex = "1"`. Pin to current stable versions.
3. Create empty module files under `src/`: `state.rs`, `topics.rs`, `git_ops.rs`, `cycles.rs`, `validate.rs`, `commands/mod.rs` (with empty `pi/`, `llm/`, `shared/` subdirs).
4. `src/main.rs` declares each module with `mod state; mod topics; ...`; empty bodies allowed (compile-only).

**Deliverables**: `skills/working-async/scripts/wkas/Cargo.toml` (deps listed above), `src/main.rs` (module declarations, `fn main()` stub), empty module files (`state.rs`, `topics.rs`, `git_ops.rs`, `cycles.rs`, `validate.rs`, `commands/mod.rs` plus subdir mod files).
**Consistency Checks**: `cargo build --release` (expected: PASS)
**Commit**: `feat(working-async): initialize wkas Cargo workspace with module skeleton`

---

## Step 2: Define clap CLI surface for all 16 subcommands

**Goal**: Wire all subcommand definitions into a clap `derive`-based CLI struct so `--help` discovers them.

**Implementation Logic**:
1. In `src/cli.rs` (new file), define a top-level `#[derive(Parser)] struct Cli { #[command(subcommand)] command: Command }`.
2. Define `enum Command` with all 16 variants tagged via `#[command(about = "...")]` and grouped via `next_help_heading`:
   - PI lifecycle: `Init { topic_slug }`, `Pause { topic }`, `Resume { topic }`, `Reopen { topic, #[arg(long)] confirm: bool }`, `Close { topic }`, `Priority { topic, level }`
   - PI read: `Status { #[arg(long)] detailed: bool }`, `Show { topic }`, `Asks`, `Next { #[arg(long)] explain: bool }`, `Validate { #[arg(long)] fix: bool, #[arg(long)] confirm: bool }`, `Repair { topic }`, `Log { topic, #[arg(long)] cycle: Option<u32> }`, `SearchReports { query, #[arg(long)] topic: Option<String>, #[arg(long, value_enum)] r#type: Option<ReportType> }`
   - PI signaling: `Ack { topic }`, `Inbox { topic, #[arg(long)] append: String, #[arg(long)] re_cycle: Option<u32> }`, `Questions { #[arg(long)] all: bool, #[arg(long)] open: bool, #[arg(long)] answered: bool }`
   - LLM cycle: `Wake { #[arg(long)] dry_run: bool }`, `Diff { topic, #[arg(long)] from: Option<u32>, #[arg(long)] to: Option<u32> }`, `BeginCycle { topic, #[arg(long)] resume: bool, #[arg(long)] abort_prior: bool }`, `FinishCycle { /* full arg list per design */ }`, `AbortCycle { topic }`
   - LLM signaling: `Ask { topic, question }`, `InboxAck { topic, #[arg(long)] items: Vec<String> }`
3. `main()` parses args via `Cli::parse()` and dispatches to a handler module per subcommand. Handlers are stubs that print "not yet implemented: <command>" and exit 0.
4. Add `--no-color` and `--json` global flags via `#[arg(global = true)]` on the top-level `Cli`.

**Deliverables**: `src/cli.rs` (Cli + Command enum), updated `src/main.rs` (calls into cli module), `src/commands/{pi,llm,shared}/*` stub modules with one function per subcommand.
**Consistency Checks**: `cargo run --release -- --help | grep -q 'finish-cycle'` (expected: PASS)
**Commit**: `feat(working-async): wire all 16 wkas subcommands into clap CLI`

---

## Step 3: Smoke-test help output

**Goal**: Confirm every subcommand's help renders without panic.

**Implementation Logic**:
1. Add an integration test at `tests/help_smoke.rs` that invokes `wkas --help` and `wkas <subcmd> --help` for each of the 16 subcommands, asserting non-empty stdout and exit code 0.
2. Run the test; fix any clap derive issues that surface.

**Deliverables**: `tests/help_smoke.rs` (~50 LOC, one test per subcommand)
**Consistency Checks**: `cargo test --release help_smoke` (expected: PASS)
**Commit**: `test(working-async): smoke-test wkas help output for all subcommands`
