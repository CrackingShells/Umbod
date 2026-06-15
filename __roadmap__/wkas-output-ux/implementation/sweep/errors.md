# error formatter

**Goal**: Give `main.rs::format_error` the canon human form — a red left-gutter `▏` + red `error[CODE]` + message on stderr — with a stderr-aware colour decision; the `--json` `ErrEnvelope` and all exit codes stay byte-stable.
**Pre-conditions**:
- [ ] `show`/`status`/`mutating-summaries` leaves done (`HumanRenderer`, `Field::Severity`, gutter via `paint_accent_glyph`, `ux::color` exist).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `--json` error output UNCHANGED: single-line `{"ok":false,"code":"E_…","error":"…"}` (the `ErrEnvelope`); existing error JSON tests stay green.
- ⬜ Exit-code taxonomy UNCHANGED (every `WkasError` code→exit mapping intact; `E_INTERNAL`=15 fallback preserved).
- ⬜ Human error (stderr): red gutter `▏` + `error[CODE]` (code in `c.halted`/red) + message; no retired glyph; the `error[<CODE>]` substring is preserved (greppable).
- ⬜ Colour decision is stderr-aware: honours `--no-color`, `NO_COLOR`, and isatty(STDERR) (not stdout); piping stderr to a file yields no escapes.
- ⬜ No new `#[allow(...)]`; suppression scan over `src/commands`+`src/ux` stays EMPTY.
**References**: `src/main.rs::format_error` (current `wkas: error[<code>]: <message>`); `src/ux/json.rs::ErrEnvelope`; `src/ux/error.rs` (`WkasError`, `code()`, `exit_code()`); `src/ux/color.rs::detect`/`detect_for_writer`; `src/ux/render/{human,doc}.rs`. Canon `__canons__/wkas-output-ux/` (Ch.1 `c.halted`; Ch.4 error = coloured word + red gutter, no glyph).

## Step 1: stderr-aware colour decision
**Goal**: A colour decision keyed on STDERR (errors print there), reusing the existing precedence.
**Implementation Logic**:
In `src/ux/color.rs` add a stderr-aware constructor (e.g. `detect_stderr(global_no_color: bool)` mirroring `detect` but probing `std::io::stderr().is_terminal()`), keeping the precedence `--no-color` → `NO_COLOR` → isatty. WHY: `format_error` writes to stderr; using the stdout probe would mis-decide when stdout is a pipe but stderr is a TTY (or vice-versa). No behaviour change to the existing `detect` (stdout) used by read commands.
**Deliverables**: `src/ux/color.rs` — `detect_stderr` (+ unit test: forced-on wraps, disabled is bare).
**Consistency Checks**: `cargo test -p wkas color::` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add stderr-aware colour detection`

## Step 2: format_error → canon human form
**Goal**: Render the human error via the canon (red gutter + coloured code); keep JSON + exit codes.
**Implementation Logic**:
In `src/main.rs`, build a `ColorConfig` via `detect_stderr(args.no_color)` and render the human error as a red-gutter line: a `Document` with `accent = Severity::Bad` (red `▏`) + a line containing `error[<CODE>]` (code as `Field::Severity{text, severity:Bad}` → red) and the message, rendered by `HumanRenderer` to a string written to stderr — OR, if a one-line `paint_accent_glyph` + `paint_*` composition is cleaner, use that (colour ONLY via `ux::color`/renderer, no raw `\x1b` in main.rs). Keep the JSON branch emitting `ErrEnvelope::to_line()` (UNCHANGED). The `code`/`exit_code` resolution and `ExitCode::from(exit_code)` mapping stay exactly as-is. Update error tests (e.g. `tests/ux_errors_summaries.rs`) human assertions to the canon (assert `error[E_…]` substring present, no retired glyph, no raw escape when `--no-color`/piped); JSON + exit-code assertions UNCHANGED. WHY: errors get canon emphasis while the machine contract (envelope + exit codes) is untouched.
**Deliverables**: `src/main.rs::format_error` (canon human via stderr `ColorConfig`; JSON + exit map unchanged); updated error human tests.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render errors with a red gutter and coloured code`

## Step 3: Lint + sweep
**Goal**: Clean tree; confirm invariants.
**Implementation Logic**:
Resolve clippy WITHOUT new `#[allow(...)]`; confirm `COLGREP_BYPASS=1 grep -rn '#\[allow(dead_code)\]\|#\[allow(unused_imports)\]' src/commands src/ux` is EMPTY and no retired glyph/raw `\x1b` in `main.rs`. Confirm full suite green. WHY: close the final sweep leaf clean.
**Deliverables**: clean `cargo clippy -- -D warnings`; documented grep results.
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `chore(wkas-output-ux): error formatter lint-clean and glyph-free`
