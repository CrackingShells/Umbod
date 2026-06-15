# Verification pass

**Goal**: Close the campaign: delete the now-dead `symbols` module, resolve/justify the `mod ux` dead-code allow, audit crate-wide invariants, run the full behavioral matrix (TTY/pipe/NO_COLOR/each `--format`), and capture a before/after `wkas show` snapshot in a verification report.
**Pre-conditions**:
- [ ] All sweep leaves done (show, search-reports, log, validate-repair, status, questions, next, diff, wake, mutating-summaries, errors).
**Success Gates**:
- ⬜ `cargo test -p wkas` fully green; `cargo clippy -- -D warnings` zero.
- ⬜ Dead `src/ux/symbols.rs` deleted (all 6 glyph constants were unreferenced); `pub mod symbols;` + its doc removed from `src/ux/mod.rs`.
- ⬜ `#[allow(dead_code)] mod ux;` in `main.rs` either removed (if the binary now keeps `ux` fully live) OR retained with a precise justification of which lib-exposed-but-binary-unused items require it (pre-existing lib+bin dual-compile pattern). No NEW module allow added.
- ⬜ Crate-wide invariants hold: NO retired glyph (`✓ ✗ ⚠ ⏸ 🔒`) in any production path; NO `Styler`/`commands::pi::style` reference; ZERO campaign `#[allow(dead_code)]`/`#[allow(unused_imports)]` in `src/commands`+`src/ux`; `ux::color` is the sole colour authority (no raw `\x1b` outside `ux::color`).
- ⬜ Behavioral matrix passes: a fixture topic exists; `wkas show`/`status`/`search-reports`/`validate`/a mutating command/an error path each run in `--format human` (TTY-forced), `--format json`, `--format llm`; `wkas status | cat` and `> file` contain NO raw ANSI; `NO_COLOR=1` and `--no-color` suppress colour.
- ⬜ A verification report `__reports__/wkas_ux/05-output_ux_verification_v0.md` records the matrix results + a before/after `wkas show` snapshot.
**References**: R01 `__reports__/wkas_ux/04-output_ux_architecture_v0.md`; canon `__canons__/wkas-output-ux/`; symbols finding (mutating-summaries verifier). `src/ux/symbols.rs`, `src/ux/mod.rs`, `src/main.rs`.

## Step 1: Delete dead symbols module; resolve mod ux allow
**Goal**: Remove dead surface; eliminate or justify the module allow without suppression debt.
**Implementation Logic**:
Confirm (grep) `ux::symbols::{OK,BAD,WARN,ARROW,PAUSE,LOCK}` are referenced nowhere in `src`/`tests`; delete `src/ux/symbols.rs`, remove `pub mod symbols;` and its bullet from the `src/ux/mod.rs` doc comment. Then try removing `#[allow(dead_code)]` from `mod ux;` in `main.rs` and run `cargo build` + `cargo clippy -- -D warnings`: if clean, drop the allow; if dead-code warnings remain, restore it and record exactly which `ux` items are dead-in-binary (lib/test-only) to justify it — do NOT add per-item allows. WHY: the canon retired the glyph vocabulary, so the module is pure dead weight; the module allow must be either unnecessary or precisely justified.
**Deliverables**: deleted `src/ux/symbols.rs`; updated `src/ux/mod.rs`; `main.rs` `mod ux` allow removed-or-justified (with a one-line note).
**Consistency Checks**: `cargo clippy -- -D warnings` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): delete dead symbols module; resolve mod ux allow`

## Step 2: Crate-wide invariant audit + full suite
**Goal**: Prove the campaign's invariants hold across the whole crate.
**Implementation Logic**:
Run and record: `COLGREP_BYPASS=1 grep -rn '✓\|✗\|⚠\|⏸\|🔒' src` (only test-assertions-of-absence/doc comments allowed — zero production); `grep -rn 'Styler\|commands::pi::style' src tests` (empty); `grep -rn '#\[allow(dead_code)\]\|#\[allow(unused_imports)\]' src/commands src/ux` (empty); confirm no raw `\x1b` outside `src/ux/color.rs` in production. Run full `cargo test -p wkas` + `cargo clippy -- -D warnings`. WHY: a single audit that the render-from-model + canon + suppression-free state is real, not per-leaf-local. (No commit if nothing to change — record results in the Step-3 report.)
**Deliverables**: recorded grep + test + clippy results (carried into the Step-3 report).
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `test(wkas-output-ux): crate-wide invariant audit green`

## Step 3: Behavioral matrix + verification report
**Goal**: Exercise the real binary across modes and capture a reviewable before/after.
**Implementation Logic**:
Build the release binary. Using a fixture topic (reuse an existing test fixture or scaffold a minimal `__threads__/<slug>` in a temp dir via `wkas init`), run `wkas show`/`status`/`search-reports`/`validate`/a mutating command/an error path in `--format human` (force colour for the capture), `--format json`, and `--format llm`; and verify `wkas status | cat`, `wkas status > f`, `NO_COLOR=1 wkas status`, `wkas --no-color status` emit NO ANSI escapes. Author `__reports__/wkas_ux/05-output_ux_verification_v0.md` (writing-reports style) recording: the matrix table (command × mode × pass/fail), the piping/NO_COLOR results, and a BEFORE (pre-campaign, from git history) vs AFTER `wkas show` snapshot demonstrating the readability gain. WHY: stakeholder-reviewable proof the UX goal is met end-to-end. Update `__reports__/wkas_ux/README.md` index.
**Deliverables**: `__reports__/wkas_ux/05-output_ux_verification_v0.md`; updated reports README.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `docs(wkas-output-ux): add output-UX verification report with before/after snapshot`
