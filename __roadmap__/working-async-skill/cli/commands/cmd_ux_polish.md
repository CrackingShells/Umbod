# cmd_ux_polish

**Goal**: Cross-cutting UX: terminal-aware colored output (deferring to `LS_COLORS`/`NO_COLOR`), structured `--json` output, consistent error formatting, mutating-command summaries.
**Pre-conditions**:
- [ ] Branch `task/cmd-ux-polish` from `milestone/working-async-skill`
- [ ] All other command leaves drafted (this leaf integrates across them)
**Success Gates**:
- ✅ Color rendering respects `NO_COLOR` env and `--no-color` flag
- ✅ State-specific colors (green/yellow/red/grey) applied consistently across `status`, `asks`, `show`
- ✅ `--json` flag produces parseable JSON for every read command
- ✅ Every mutating command prints a "what just happened" one-line summary on success
- ✅ Errors use a consistent structured format: `wkas: error[<code>]: <message>` to stderr, exit code from a stable enum
**References**: [R01 §UX requirements](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Color subsystem

**Goal**: Terminal-aware coloring with respect for user config.

**Implementation Logic**:
1. New module `src/ux/color.rs`:
   - `pub struct ColorConfig { enabled: bool, ls_colors: Option<HashMap<String, String>> }`.
   - `pub fn detect(global_no_color: bool) -> ColorConfig`: checks `NO_COLOR` env, `--no-color` flag, terminal-is-tty (`atty` crate), `LS_COLORS` parsing.
   - `pub fn paint_state(s: TopicState, cfg: &ColorConfig) -> String`: returns ANSI-colored or plain string per state.
   - `pub fn paint_path(p: &Path, cfg: &ColorConfig) -> String`: defers to LS_COLORS if available; else default.
2. Wire into the existing read commands (`status`, `show`, `asks`, `next`, `log`, `validate`).
3. Tests in `tests/ux_color.rs` confirm `NO_COLOR=1` and `--no-color` produce plain output; tty detection mocked.

**Deliverables**: `src/ux/color.rs::{ColorConfig, detect, paint_state, paint_path}`. Wiring updates in read commands. `tests/ux_color.rs`.
**Consistency Checks**: `cargo test --release ux_color` (expected: PASS)
**Commit**: `feat(working-async): add terminal-aware color subsystem honoring NO_COLOR and LS_COLORS`

---

## Step 2: JSON output mode

**Goal**: Every read command supports `--json`.

**Implementation Logic**:
1. Define structured response types per command in `src/ux/json.rs` (e.g., `StatusJson`, `AsksJson`, `NextJson`, `ValidateJson`, `LogJson`, `DiffJson`, `ShowJson`).
2. Each command's `run_*` function takes a `json: bool` flag (already added in earlier leaves) and dispatches to either human renderer or JSON renderer.
3. JSON output goes to stdout; on error, JSON-formatted error to stderr (`{ "error": "...", "code": "..." }`).
4. Tests in `tests/ux_json.rs` parse JSON output of each command and assert schema.

**Deliverables**: `src/ux/json.rs` with response types. JSON renderers in each command module. `tests/ux_json.rs`.
**Consistency Checks**: `cargo test --release ux_json` (expected: PASS)
**Commit**: `feat(working-async): add --json output mode across all read commands`

---

## Step 3: Error formatting + mutating-command summaries

**Goal**: Consistent stderr errors and stdout success summaries.

**Implementation Logic**:
1. `pub enum WkasError { ... }` with `thiserror` derive; each variant maps to a stable error code (string) and exit code (1-15 range, by category).
2. `main()` catches errors and renders `wkas: error[<code>]: <message>` to stderr (or JSON if `--json`).
3. Each mutating command (`init`, `pause`, `resume`, `reopen`, `close`, `priority`, `ack`, `inbox`, `ask`, `inbox-ack`, `begin-cycle`, `finish-cycle`, `abort-cycle`, `validate --fix --confirm`) prints a one-line "what just happened" summary on success: `✓ <verb> <object>: <details>`. Examples: `✓ initialized topic crp-structure-function (branch topic/crp-structure-function, worktree .wkas/worktrees/crp-structure-function)`.
4. Tests in `tests/ux_errors_summaries.rs`.

**Deliverables**: `src/ux/error.rs::WkasError`. Updated `main()` error handler. Per-command summary lines. `tests/ux_errors_summaries.rs`.
**Consistency Checks**: `cargo test --release ux_errors_summaries` (expected: PASS)
**Commit**: `feat(working-async): standardize error formatting and mutating-command success summaries`
